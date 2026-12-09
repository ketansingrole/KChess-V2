//! `unlogged_failure`: a failure's message shown but not logged, and the calls that log.

use super::*;

impl Lints {
    /// A failure bound by `pattern` (`Err(cause)`) whose message `body` reads without logging it.
    pub(super) fn unlogged(&mut self, pattern: &syn::Pat, body: impl FnOnce(&mut FailureUse<'_>)) {
        let mut bound = Vec::new();
        failures(pattern, &mut bound);
        if bound.is_empty() {
            return;
        }
        let mut read = FailureUse {
            bound: &bound,
            message: None,
            logged: false,
        };
        body(&mut read);
        if let (Some(span), false) = (read.message, read.logged) {
            self.report(
                span,
                "unlogged_failure",
                "a failure's message is shown but not logged: show it through `Loading` \
                 (`load`, `settle`, `failed`) or `loading::failure(area, &cause)`, which log it",
            );
        }
    }
}

/// The names `Err(…)` binds anywhere in `pattern`.
pub(super) fn failures(pattern: &syn::Pat, bound: &mut Vec<String>) {
    match pattern {
        syn::Pat::TupleStruct(tuple) => {
            let is_err = tuple
                .path
                .segments
                .last()
                .is_some_and(|last| last.ident == "Err");
            for inner in &tuple.elems {
                match inner {
                    syn::Pat::Ident(ident) if is_err => bound.push(ident.ident.to_string()),
                    other => failures(other, bound),
                }
            }
        }
        syn::Pat::Tuple(tuple) => tuple.elems.iter().for_each(|inner| failures(inner, bound)),
        syn::Pat::Or(or) => or.cases.iter().for_each(|inner| failures(inner, bound)),
        syn::Pat::Reference(reference) => failures(&reference.pat, bound),
        syn::Pat::Paren(paren) => failures(&paren.pat, bound),
        // syn 3 keeps an arm's guard in its pattern: `Err(cause) if !cause.aborted`.
        syn::Pat::Guard(guarded) => failures(&guarded.pat, bound),
        _ => {}
    }
}

/// Calls that log a failure: the log itself and the views' wrappers of it (`log`, `log_warn`),
/// `Loading`'s and `loading::failure`.
const LOGGING_CALLS: [&str; 8] = [
    "write",
    "log",
    "log_warn",
    "failed",
    "settle",
    "failure",
    "log_err",
    "warn_on_err",
];

/// Whether `name` is one of the calls that log a failure.
fn is_logging(name: &syn::Ident) -> bool {
    LOGGING_CALLS.iter().any(|logging| name == logging)
}

/// Whether running `node` logs: it calls one of `LOGGING_CALLS`.
pub(super) fn logs(node: impl FnOnce(&mut Logs)) -> bool {
    let mut found = Logs(false);
    node(&mut found);
    found.0
}

/// Whether a logging call was seen.
pub(super) struct Logs(bool);

impl<'ast> Visit<'ast> for Logs {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func
            && path
                .path
                .segments
                .last()
                .is_some_and(|last| is_logging(&last.ident))
        {
            self.0 = true;
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.0 |= is_logging(&call.method);
        visit::visit_expr_method_call(self, call);
    }
}

/// Where a failure's `.message` is read, and whether the same arm logs.
pub(super) struct FailureUse<'a> {
    bound: &'a [String],
    message: Option<Span>,
    logged: bool,
}

impl<'ast> Visit<'ast> for FailureUse<'_> {
    fn visit_expr_field(&mut self, field: &'ast syn::ExprField) {
        if let (syn::Expr::Path(base), syn::Member::Named(member)) = (&*field.base, &field.member)
            && member == "message"
            && base
                .path
                .get_ident()
                .is_some_and(|ident| self.bound.iter().any(|name| ident == name))
        {
            self.message.get_or_insert(member.span());
        }
        visit::visit_expr_field(self, field);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func
            && path
                .path
                .segments
                .last()
                .is_some_and(|last| LOGGING_CALLS.iter().any(|name| last.ident == name))
        {
            self.logged = true;
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if LOGGING_CALLS.iter().any(|name| call.method == name) {
            self.logged = true;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        // `format!("…{}", cause.message)` reads it as an expression list.
        if let Ok(args) = mac.parse_body_with(
            syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
        ) {
            args.iter().for_each(|arg| self.visit_expr(arg));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::gpui_lints::tests::lints_of;

}
