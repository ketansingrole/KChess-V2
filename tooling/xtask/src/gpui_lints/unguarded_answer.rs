use super::*;

impl Lints {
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

pub(super) struct AsksCore(pub(super) bool);

impl<'ast> Visit<'ast> for AsksCore {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.0 |= is_core_call(call);
        visit::visit_expr_method_call(self, call);
    }
}
