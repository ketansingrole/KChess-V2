//! `reentrant_update` and `ignored_update`: an entity's `update`, read for a second borrow of
//! the same entity and for a result thrown away.

use super::*;

/// `x.update(cx, |…| …)` or `x.update_in(…)`: an entity's update, by its two arguments.
pub(super) fn is_update(call: &syn::ExprMethodCall) -> bool {
    (call.method == "update" || call.method == "update_in") && call.args.len() == 2
}

/// The receiver as written, without spaces: `self.board`, `entity`.
pub(super) fn receiver(expr: &syn::Expr) -> String {
    quote::ToTokens::to_token_stream(expr)
        .to_string()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Updates of one entity inside a closure of its own update.
pub(super) struct SameUpdate<'a> {
    pub(super) entity: &'a str,
    pub(super) found: Vec<Span>,
}

impl<'ast> Visit<'ast> for SameUpdate<'_> {
    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        // An async closure runs after the update returns: its updates are its own.
        if closure.asyncness.is_none() {
            visit::visit_expr_closure(self, closure);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        // `self.x` in the closure is the same entity only when written the same way, and a
        // closure's own `this` is never the outer receiver's name.
        if is_update(call) && receiver(&call.receiver) == self.entity {
            self.found.push(call.method.span());
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {
        // An async block runs after the update returns: its updates are its own.
    }
}

#[cfg(test)]
mod tests {
    use crate::gpui_lints::tests::lints_of;

    #[test]
    fn an_entity_updated_inside_its_own_update_is_found() {
        let text = r#"
fn sync(board: &Entity<Board>, other: &Entity<Board>, cx: &mut App) {
    board.update(cx, |this, cx| {
        other.update(cx, |_, _| {});
        board.update(cx, |_, _| {});
        this.clock.update(cx, |_, _| {});
        cx.spawn(async move |cx| board.update(cx, |_, _| {})).detach();
    });
    self.page.update(cx, |page, cx| self . page.update_in(cx, |_, _, _| {}));
}
"#;
        assert_eq!(
            lints_of(text),
            [("reentrant_update", 5), ("reentrant_update", 9)]
        );
    }

    #[test]
    fn an_update_whose_result_is_let_go_is_found() {
        let text = r#"
fn wire(page: WeakEntity<Page>, cx: &mut App) {
    let _ = page.update(cx, |page, cx| page.retry(cx));
    page.update(cx, |page, cx| page.retry(cx)).ok();
    let _kept = page.update(cx, |page, cx| page.retry(cx));
}
"#;
        assert_eq!(lints_of(text), [("ignored_update", 3)]);
    }

    #[test]
    fn an_update_in_a_closure_run_inside_the_update_is_reentrant_too() {
        let text = r#"
fn sync(board: &Entity<Board>, cx: &mut App) {
    board.update(cx, |_, cx| {
        moves.iter().for_each(|_| board.update(cx, |_, _| {}));
    });
}
"#;
        assert_eq!(lints_of(text), [("reentrant_update", 4)]);
    }
}
