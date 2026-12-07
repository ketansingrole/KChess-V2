//! `unguarded_answer`: a detached task writing the core's answer into the view unguarded.

use super::*;

impl Lints {
    /// `unguarded_answer`: a detached `spawn` that asks the core and writes what it answers into
    /// the view, with nothing that lets only the latest request's answer count.
    pub(super) fn detached(&mut self, call: &syn::ExprMethodCall) {
        let syn::Expr::MethodCall(spawn) = &*call.receiver else {
            return;
        };
        if !spawn.method.to_string().starts_with("spawn") {
            return;
        }
        let body = quote::ToTokens::to_token_stream(spawn).to_string();
        let mut asks = AsksCore(self.asks_core);
        asks.visit_expr_method_call(spawn);
        let mut writes = WritesBack(false);
        writes.visit_expr_method_call(spawn);
        let writes = writes.0;
        // A guard is a word of an identifier (`is_latest_open`, `Loading`, `login_reads_epoch`).
        let guarded = body
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| GUARDS.iter().any(|guard| word.eq_ignore_ascii_case(guard)));
        if asks.0 && writes && !guarded {
            self.report(
                call.span(),
                "unguarded_answer",
                "a detached task writes the core's answer into the view with nothing to keep a \
                 later request's answer from being overwritten by an earlier one: load through \
                 `Loading` or `Live`, hold the task in its `Epoch` or `Loading` (`hold`) or a \
                 field that the next request replaces, \
                 or say why on the line before",
            );
        }
    }
}

/// What lets only the latest request's answer count: `Loading`, `Live`, `runs::Records`, an epoch
/// or turn compared when the answer comes, or a task kept in a field.
const GUARDS: [&str; 9] = [
    "loading",
    "live",
    "latest",
    "current",
    "superseded",
    "epoch",
    "settle",
    "records",
    "turn",
];

/// Whether an `update` closure in what it visits assigns to something (`this.games = games`):
/// the answer written into the view.
struct WritesBack(bool);

impl<'ast> Visit<'ast> for WritesBack {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "update" || call.method == "update_in" {
            let mut assigns = Assigns::default();
            for arg in &call.args {
                assigns.visit_expr(arg);
            }
            self.0 |= assigns.assigns && !assigns.compares;
        }
        visit::visit_expr_method_call(self, call);
    }
}

/// Whether what it visits assigns anywhere, and whether it compares one of the view's fields
/// with something (`if state.resumes != attempt { return }`): the request's own count or turn,
/// checked when its answer comes, whatever it is named.
#[derive(Default)]
struct Assigns {
    assigns: bool,
    compares: bool,
}

impl<'ast> Visit<'ast> for Assigns {
    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        self.assigns = true;
        visit::visit_expr_assign(self, assign);
    }

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        let field = |expr: &syn::Expr| matches!(expr, syn::Expr::Field(_));
        if matches!(binary.op, syn::BinOp::Eq(_) | syn::BinOp::Ne(_))
            && (field(&binary.left) || field(&binary.right))
        {
            self.compares = true;
        }
        visit::visit_expr_binary(self, binary);
    }
}

/// Whether a core call is made anywhere in what it visits.
pub(super) struct AsksCore(pub(super) bool);

impl<'ast> Visit<'ast> for AsksCore {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.0 |= is_core_call(call);
        visit::visit_expr_method_call(self, call);
    }
}

#[cfg(test)]
mod tests {
    use crate::gpui_lints::tests::lints_of;

    #[test]
    fn a_detached_answer_written_without_a_guard_is_found() {
        let text = r#"
impl Page {
    fn open(&mut self, id: String, cx: &mut Context<Self>) {
        let game = cx.global::<AppCore>().request(calls::Game { id });
        cx.spawn(async move |this, cx| {
            let game = game.await;
            this.update(cx, |this, cx| {
                this.game = game.warn_on_err();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn guarded(&mut self, id: String, cx: &mut Context<Self>) {
        let read = self.reads.start();
        let game = cx.global::<AppCore>().request(calls::Game { id });
        cx.spawn(async move |this, cx| {
            let game = game.await;
            this.update(cx, |this, cx| {
                if this.reads.is_current(read) {
                    this.game = game.warn_on_err();
                }
            })
            .ok();
        })
        .detach();
    }

    fn kept(&mut self, id: String, cx: &mut Context<Self>) {
        let game = cx.global::<AppCore>().request(calls::Game { id });
        cx.spawn(async move |this, cx| {
            let game = game.await;
            this.update(cx, |this, cx| this.loading.settle(game, cx)).ok();
        })
        .detach();
    }

    fn told(&mut self, cx: &mut Context<Self>) {
        let sent = cx.global::<AppCore>().request(calls::Open { id });
        cx.spawn(async move |_, _| {
            sent.await.warn_on_err();
        })
        .detach();
    }
}
"#;
        assert_eq!(lints_of(text), [("unguarded_answer", 5)]);
    }
}
