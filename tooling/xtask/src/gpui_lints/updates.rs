use super::*;

pub(super) fn is_update(call: &syn::ExprMethodCall) -> bool {
    (call.method == "update" || call.method == "update_in") && call.args.len() == 2
}

pub(super) fn receiver(expr: &syn::Expr) -> String {
    quote::ToTokens::to_token_stream(expr)
        .to_string()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

pub(super) struct SameUpdate<'a> {
    pub(super) entity: &'a str,
    pub(super) found: Vec<Span>,
}

impl<'ast> Visit<'ast> for SameUpdate<'_> {
    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        if closure.asyncness.is_none() {
            visit::visit_expr_closure(self, closure);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if is_update(call) && receiver(&call.receiver) == self.entity {
            self.found.push(call.method.span());
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
}
