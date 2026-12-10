use proc_macro2::Span;
use syn::visit::{self, Visit};

#[derive(Default)]
pub(super) struct Motion {
    pub(super) frames: Vec<Span>,
    pub(super) reads_setting: bool,
}

impl<'ast> Visit<'ast> for Motion {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "request_animation_frame" {
            self.frames.push(call.method.span());
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_ident(&mut self, ident: &'ast proc_macro2::Ident) {
        if ident == "reduce_motion" {
            self.reads_setting = true;
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for expr in super::macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }
}

pub(super) fn unreduced(sig: &syn::Signature, block: &syn::Block) -> Vec<Span> {
    let mut motion = Motion::default();
    motion.visit_signature(sig);
    motion.visit_block(block);
    if motion.reads_setting {
        Vec::new()
    } else {
        motion.frames
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::lints_of;

    #[test]
    fn a_frame_loop_reads_reduce_motion() {
        let text = r#"
fn glide(window: &mut Window, cx: &mut App) {
    if !cx.reduce_motion() {
        window.request_animation_frame();
    }
}
fn slide(window: &mut Window) {
    window.request_animation_frame();
}
impl Board {
    fn render_pieces(&self, window: &mut Window) {
        let tick = || window.request_animation_frame();
    }
    fn render_held(&self, reduce_motion: bool, window: &mut Window) {
        window.request_animation_frame();
    }
}
"#;
        assert_eq!(
            lints_of(text),
            [("unreduced_motion", 8), ("unreduced_motion", 12)]
        );
    }
}
