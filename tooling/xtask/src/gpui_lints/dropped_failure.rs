//! `dropped_failure`: a core call's answer whose failure is thrown away.

use super::*;

impl Lints {
    /// The core calls' failures `body`, one function's, throws away.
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

/// A call to the core: `request`, `request_now` or `lookup` with one argument, the call itself
/// (`core.request(calls::Library {})`); HTTP clients' `request(method, url)` take two.
pub(super) fn is_core_call(call: &syn::ExprMethodCall) -> bool {
    ["request", "request_now", "lookup"]
        .iter()
        .any(|name| call.method == name)
        && call.args.len() == 1
}

/// Whether `expr`'s value comes from a core call: the call itself, awaited or not, a closure's
/// answer (`this.update(cx, |_, cx| core.request(…))`), a branch's or a block's last value, or one
/// wrapped (`Some(core.request(…))`). A value merely computed after a call asked the core
/// (`let rebuilt = { let rated = core.request(…).await…; Some(series(rated)) }`) is not one.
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
        // Several calls made at once, awaited later by field (`calls.0.await`).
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

/// The names a pattern binds.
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

/// Whether `pattern` is `Ok(…)`.
fn is_ok_pattern(pattern: &syn::Pat) -> bool {
    matches!(pattern, syn::Pat::TupleStruct(tuple)
        if tuple.path.segments.last().is_some_and(|last| last.ident == "Ok"))
}

/// Whether `pattern` is `Err(_)`: the failure matched and not bound.
fn is_ignored_failure(pattern: &syn::Pat) -> bool {
    matches!(pattern, syn::Pat::TupleStruct(tuple)
        if tuple.path.segments.last().is_some_and(|last| last.ident == "Err")
            && tuple.elems.iter().all(|inner| matches!(inner, syn::Pat::Wild(_))))
}

/// One function's core answers, by the names they are bound to (the call, its awaited answer and
/// what that is bound to next), and where a failure of one is thrown away.
#[derive(Default)]
struct Answers {
    names: Vec<String>,
    found: Vec<Span>,
}

impl Answers {
    /// Whether `expr` is an answer: a name bound to one, awaited or not, or a core call itself.
    fn is_answer(&self, expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::Await(awaited) => self.is_answer(&awaited.base),
            syn::Expr::Paren(paren) => self.is_answer(&paren.expr),
            // One of several calls made together (`calls.0.await` of `let calls = (…, …)`); a
            // named field (`saved.profile` in `Ok(saved) =>`) is a value already answered.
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

    /// The names `pattern` binds from `init` that hold an answer.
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

    /// Answers passed to a call are its to handle (`loading.settle(turn, area, &answer)`,
    /// `this.show(answer)`): no longer this function's.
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

    fn visit_item(&mut self, _: &'ast syn::Item) {
        // A function inside this one is read as its own.
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let Some(init) = &local.init {
            let answer = self.is_answer(&init.expr);
            match (&local.pat, &init.diverge) {
                // `let _ = answer.await`: the failure goes with the rest.
                (syn::Pat::Wild(wild), None) if answer => self.found.push(wild.span()),
                // `let Ok(x) = answer else { return }`: unless the `else` logs.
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
                // `unwrap_or_else(|cause| …)` may log it; `|_|` cannot.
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
            // `if let Ok(x) = answer` and `if let Ok(x) = answer && …` with no `else`.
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
            // `Err(cause) if !cause.aborted => …` before it: `Err(_)` is only what that one
            // leaves (a cancelled search).
            let mut sorted = false;
            for arm in &matched.arms {
                if is_ignored_failure(&arm.pat) && !sorted && !logs(|log| log.visit_expr(&arm.body))
                {
                    self.found.push(arm.pat.span());
                }
                let mut bound = Vec::new();
                failures(&arm.pat, &mut bound);
                sorted |= matches!(arm.pat, syn::Pat::Guard(_)) && !bound.is_empty();
            }
        }
        visit::visit_expr_match(self, matched);
    }
}

#[cfg(test)]
mod tests {
    use crate::gpui_lints::tests::lints_of;

}
