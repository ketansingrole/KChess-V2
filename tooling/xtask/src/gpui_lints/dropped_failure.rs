use super::*;

impl Lints {
    pub(super) fn dropped(&mut self, body: &syn::Block) {
        let mut answers = Answers::default();
        answers.visit_block(body);
        for span in answers.found {
            self.report(
                span,
                "dropped_failure",
                "a core call's failure is thrown away, neither shown nor logged: log it \
                 (`.warn_on_err()`, `loading::failure(area, &cause)`) or show it through `Loading`",
            );
        }
    }
}

pub(super) fn is_core_call(call: &syn::ExprMethodCall) -> bool {
    ["request", "request_now", "lookup"]
        .iter()
        .any(|name| call.method == name)
        && call.args.len() == 1
}

fn asks_core(expr: &syn::Expr) -> bool {
    let tail = |block: &syn::Block| match block.stmts.last() {
        Some(syn::Stmt::Expr(last, None)) => asks_core(last),
        _ => false,
    };
    match expr {
        syn::Expr::MethodCall(call) => {
            is_core_call(call) || asks_core(&call.receiver) || call.args.iter().any(asks_core)
        }
        syn::Expr::Call(call) => call.args.iter().any(asks_core),
        syn::Expr::Closure(closure) => asks_core(&closure.body),
        syn::Expr::Await(awaited) => asks_core(&awaited.base),
        syn::Expr::Paren(paren) => asks_core(&paren.expr),
        syn::Expr::Reference(reference) => asks_core(&reference.expr),
        syn::Expr::Tuple(tuple) => tuple.elems.iter().any(asks_core),
        syn::Expr::Block(block) => tail(&block.block),
        syn::Expr::If(branch) => {
            tail(&branch.then_branch)
                || branch
                    .else_branch
                    .as_ref()
                    .is_some_and(|(_, otherwise)| asks_core(otherwise))
        }
        syn::Expr::Match(matched) => matched.arms.iter().any(|arm| asks_core(&arm.body)),
        _ => false,
    }
}

fn bound_names(pattern: &syn::Pat, names: &mut Vec<String>) {
    struct Names<'a>(&'a mut Vec<String>);
    impl<'ast> Visit<'ast> for Names<'_> {
        fn visit_pat_ident(&mut self, ident: &'ast syn::PatIdent) {
            self.0.push(ident.ident.to_string());
            visit::visit_pat_ident(self, ident);
        }
    }
    Names(names).visit_pat(pattern);
}

fn is_ok_pattern(pattern: &syn::Pat) -> bool {
    matches!(pattern, syn::Pat::TupleStruct(tuple)
        if tuple.path.segments.last().is_some_and(|last| last.ident == "Ok"))
}

fn is_ignored_failure(pattern: &syn::Pat) -> bool {
    matches!(pattern, syn::Pat::TupleStruct(tuple)
        if tuple.path.segments.last().is_some_and(|last| last.ident == "Err")
            && tuple.elems.iter().all(|inner| matches!(inner, syn::Pat::Wild(_))))
}

#[derive(Default)]
struct Answers {
    names: Vec<String>,
    found: Vec<Span>,
}

impl Answers {
    fn is_answer(&self, expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::Await(awaited) => self.is_answer(&awaited.base),
            syn::Expr::Paren(paren) => self.is_answer(&paren.expr),
            syn::Expr::Field(field) if matches!(field.member, syn::Member::Unnamed(_)) => {
                self.is_answer(&field.base)
            }
            syn::Expr::Path(path) => path
                .path
                .get_ident()
                .is_some_and(|ident| self.names.iter().any(|name| ident == name)),
            syn::Expr::MethodCall(call) => is_core_call(call),
            _ => false,
        }
    }

    fn bind(&mut self, pattern: &syn::Pat, init: &syn::Expr) {
        let pattern = match pattern {
            syn::Pat::Type(typed) => &*typed.pat,
            other => other,
        };
        match (pattern, init) {
            (syn::Pat::Tuple(patterns), syn::Expr::Tuple(values)) => {
                for (pattern, value) in patterns.elems.iter().zip(&values.elems) {
                    self.bind(pattern, value);
                }
            }
            (syn::Pat::Wild(_), _) => {}
            _ if self.is_answer(init) || asks_core(init) => {
                bound_names(pattern, &mut self.names);
            }
            _ => {}
        }
    }

    fn hand_over<'a>(&mut self, args: impl IntoIterator<Item = &'a syn::Expr>) {
        for arg in args {
            let arg = match arg {
                syn::Expr::Reference(reference) => &*reference.expr,
                other => other,
            };
            if let syn::Expr::Path(path) = arg
                && let Some(ident) = path.path.get_ident()
            {
                self.names.retain(|name| ident != name);
            }
        }
    }
}

impl<'ast> Visit<'ast> for Answers {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        self.hand_over(&call.args);
        visit::visit_expr_call(self, call);
    }

    fn visit_item(&mut self, _: &'ast syn::Item) {}

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let Some(init) = &local.init {
            let answer = self.is_answer(&init.expr);
            match (&local.pat, &init.diverge) {
                (syn::Pat::Wild(wild), None) if answer => self.found.push(wild.span()),
                (pattern, Some((_, otherwise)))
                    if answer
                        && is_ok_pattern(pattern)
                        && !logs(|log| log.visit_expr(otherwise)) =>
                {
                    self.found.push(pattern.span());
                }
                _ => {}
            }
            self.bind(&local.pat, &init.expr);
        }
        visit::visit_local(self, local);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if self.is_answer(&call.receiver) {
            let method = call.method.to_string();
            let dropped = match method.as_str() {
                "ok" | "unwrap_or" | "unwrap_or_default" => true,
                "unwrap_or_else" => call.args.iter().any(|arg| {
                    matches!(arg, syn::Expr::Closure(closure)
                        if closure.inputs.iter().all(|input| matches!(input, syn::Pat::Wild(_)))
                            && !logs(|log| log.visit_expr(&closure.body)))
                }),
                _ => false,
            };
            if dropped {
                self.found.push(call.method.span());
            }
        }
        self.hand_over(&call.args);
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_if(&mut self, branch: &'ast syn::ExprIf) {
        if branch.else_branch.is_none() {
            let mut conditions = vec![&*branch.cond];
            while let Some(condition) = conditions.pop() {
                match condition {
                    syn::Expr::Binary(both) if matches!(both.op, syn::BinOp::And(_)) => {
                        conditions.extend([&*both.left, &*both.right]);
                    }
                    syn::Expr::Let(binding)
                        if is_ok_pattern(&binding.pat) && self.is_answer(&binding.expr) =>
                    {
                        self.found.push(binding.pat.span());
                    }
                    _ => {}
                }
            }
        }
        visit::visit_expr_if(self, branch);
    }

    fn visit_expr_match(&mut self, matched: &'ast syn::ExprMatch) {
        if self.is_answer(&matched.expr) {
            let mut failure_sorted_by_guard = false;
            for arm in &matched.arms {
                if is_ignored_failure(&arm.pat)
                    && !failure_sorted_by_guard
                    && !logs(|log| log.visit_expr(&arm.body))
                {
                    self.found.push(arm.pat.span());
                }
                let mut bound = Vec::new();
                failures(&arm.pat, &mut bound);
                failure_sorted_by_guard |=
                    matches!(arm.pat, syn::Pat::Guard(_)) && !bound.is_empty();
            }
        }
        visit::visit_expr_match(self, matched);
    }
}
