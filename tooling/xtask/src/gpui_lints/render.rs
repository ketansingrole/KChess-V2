use super::*;

const BLOCKING_CALLS: [(&str, &str); 6] = [
    ("fs", "*"),
    ("File", "open"),
    ("File", "create"),
    ("thread", "sleep"),
    ("Command", "new"),
    ("Path", "exists"),
];

const FIELD_WRITES: [&str; 18] = [
    "retain",
    "insert",
    "remove",
    "push",
    "push_back",
    "push_front",
    "clear",
    "truncate",
    "extend",
    "drain",
    "append",
    "pop",
    "take",
    "get_or_insert",
    "get_or_insert_with",
    "sort",
    "sort_by",
    "sort_by_key",
];

const BLOCKING_METHODS: [&str; 7] = [
    "exists",
    "try_exists",
    "is_file",
    "is_dir",
    "canonicalize",
    "read_dir",
    "symlink_metadata",
];

pub(super) struct InRender<'a> {
    pub(super) lints: &'a mut Lints,
    pub(super) borrowed: bool,
}

impl<'ast> Visit<'ast> for InRender<'_> {
    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        if self.borrowed && closure.asyncness.is_none() && names_self(&closure.body) {
            visit::visit_expr_closure(self, closure);
        }
    }

    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}

    fn visit_item(&mut self, _: &'ast syn::Item) {}

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for expr in macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }

    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        self.assigned(&assign.left);
        visit::visit_expr_assign(self, assign);
    }

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        use syn::BinOp::*;
        let assigns = matches!(
            binary.op,
            AddAssign(_)
                | SubAssign(_)
                | MulAssign(_)
                | DivAssign(_)
                | RemAssign(_)
                | BitXorAssign(_)
                | BitAndAssign(_)
                | BitOrAssign(_)
                | ShlAssign(_)
                | ShrAssign(_)
        );
        if assigns {
            self.assigned(&binary.left);
        }
        visit::visit_expr_binary(self, binary);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let method = call.method.to_string();
        if FIELD_WRITES.contains(&method.as_str()) {
            self.assigned_at(&call.receiver, call.method.span());
        }
        if method == "notify" && call.args.is_empty() {
            self.lints.report(
                call.method.span(),
                "notify_in_render",
                "`notify` in `render` asks for another frame every frame: notify where the state \
                 changes, in the handler or task that changed it",
            );
        } else if is_update(call) {
            self.lints.report(
                call.method.span(),
                "update_in_render",
                "`update` in `render` changes state while drawing it: change it in the handler or \
                 task that learned of the change",
            );
        } else if BLOCKING_METHODS.contains(&method.as_str()) && call.args.is_empty() {
            self.lints.report(
                call.method.span(),
                "blocking_in_render",
                format!(
                    "`{method}` asks the disk from `render`, on the main thread: read it in \
                     `cx.background_spawn` and keep the answer"
                ),
            );
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func {
            let segments: Vec<String> = path
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            if let [.., module, function] = segments.as_slice()
                && module == "mem"
                && matches!(function.as_str(), "take" | "replace" | "swap")
                && let Some(syn::Expr::Reference(place)) = call.args.first()
                && place.mutability.is_some()
            {
                self.assigned(&place.expr);
            }
            if let [.., module, function] = segments.as_slice() {
                let blocking = BLOCKING_CALLS
                    .iter()
                    .any(|(m, f)| module == m && (*f == "*" || function == f));
                if blocking {
                    self.lints.report(
                        call.func.span(),
                        "blocking_in_render",
                        format!(
                            "`{module}::{function}` waits from `render`, on the main thread: run it \
                             in `cx.background_spawn` and keep the answer"
                        ),
                    );
                }
            }
        }
        visit::visit_expr_call(self, call);
    }
}

impl InRender<'_> {
    fn assigned(&mut self, place: &syn::Expr) {
        self.assigned_at(place, place.span());
    }

    fn assigned_at(&mut self, place: &syn::Expr, at: Span) {
        let mut root = place;
        loop {
            root = match root {
                syn::Expr::Field(field) => &field.base,
                syn::Expr::Paren(paren) => &paren.expr,
                _ => break,
            };
        }
        let of_self = matches!(root, syn::Expr::Path(path) if path.path.is_ident("self"));
        if of_self && !std::ptr::eq(root, place) {
            self.lints.report(
                at,
                "assign_in_render",
                "`render` changes the view's state while drawing it: change it where its inputs \
                 change (the handler, task or subscription that learned of it), and let `render` \
                 read it",
            );
        }
    }
}

pub(super) fn borrows_self(sig: &syn::Signature) -> bool {
    sig.receiver()
        .is_some_and(|receiver| matches!(receiver.kind, syn::ReceiverKind::Reference(..)))
}

pub(super) fn names_self(expr: &syn::Expr) -> bool {
    fn in_tokens(tokens: proc_macro2::TokenStream) -> bool {
        tokens.into_iter().any(|token| match token {
            proc_macro2::TokenTree::Ident(ident) => ident == "self",
            proc_macro2::TokenTree::Group(group) => in_tokens(group.stream()),
            _ => false,
        })
    }
    in_tokens(quote::ToTokens::to_token_stream(expr))
}
