//! `small_target`, `unnamed_button` and `loading_grows`: a kit button's chain, judged once.

use super::*;

impl Lints {
    /// The kit button `call`'s chain builds, judged once, from the whole chain: its shorter tails
    /// are visited after it, and would miss a `min_h` or a `label` that follows. An `.xsmall()`
    /// without a `min_h` that keeps it a 24 px target, no name anywhere in the chain (its
    /// `when` closures too) unless the call it is given to names it (`named`), and a `.loading`
    /// with no icon for its spinner to stand in.
    pub(super) fn button(&mut self, call: &syn::ExprMethodCall, named: bool) {
        let mut methods = Vec::new();
        let mut links = Vec::new();
        let mut link = call;
        let root = loop {
            methods.push(&link.method);
            links.push(link);
            match &*link.receiver {
                syn::Expr::MethodCall(inner) => link = inner,
                other => break other,
            }
        };
        let is_button = matches!(root, syn::Expr::Call(constructor)
            if matches!(&*constructor.func, syn::Expr::Path(path)
                if path.path.segments.len() >= 2
                    && path.path.segments.iter().rev().nth(1).is_some_and(|s| s.ident == "Button")
                    && path.path.segments.last().is_some_and(|s| s.ident == "new")));
        let mut first = false;
        for method in &methods {
            let start = method.span().start();
            first |= self.judged.insert((start.line, start.column));
        }
        if !is_button || !first {
            return;
        }
        let label = links
            .iter()
            .find(|link| link.method == "label")
            .and_then(|link| Some((link.method.span(), literal(link.args.first()?)?)));
        let glyph = links
            .iter()
            .find(|link| link.method == "icon")
            .and_then(|link| match link.args.first()? {
                syn::Expr::Call(icon)
                    if matches!(&*icon.func, syn::Expr::Path(path)
                    if path.path.segments.last().is_some_and(|last| last.ident == "icon")) =>
                {
                    literal(icon.args.first()?)
                }
                _ => None,
            });
        if let (Some((span, label)), Some(icon)) = (label, glyph) {
            self.labelled.push(Labelled {
                label,
                icon,
                line: line(span),
            });
        }
        if !methods.iter().any(|method| *method == "min_h") {
            for method in methods.iter().filter(|method| **method == "xsmall") {
                self.report(
                    method.span(),
                    "small_target",
                    "a kit button made `.xsmall()` is 20 px, under the 24 px a target needs: use \
                     `.small()`, or `widgets::text_button` for one that reads as text",
                );
            }
        }
        if let Some(loading) = methods.iter().find(|method| **method == "loading") {
            let mut icon = Calls("icon", false);
            icon.visit_expr_method_call(call);
            if !icon.1 {
                self.report(
                    loading.span(),
                    "loading_grows",
                    "a kit button with `.loading` and no `.icon` grows by its spinner while busy, \
                     moving what is beside it: give it an icon, which the spinner stands in for",
                );
            }
        }
        let mut name = Named(named);
        name.visit_expr_method_call(call);
        if !name.0 {
            self.report(
                root.span(),
                "unnamed_button",
                "a kit button with no `.label` or `.accessibility_label` has no name for a screen \
                 reader (a child's text names nothing): add one, or use `widgets::trailing_icon`",
            );
        }
    }
}

/// Whether a button chain names its button anywhere: `.label(…)`, `.accessibility_label(…)`.
struct Named(bool);

impl<'ast> Visit<'ast> for Named {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.0 |= call.method == "label" || call.method == "accessibility_label";
        visit::visit_expr_method_call(self, call);
    }
}

/// Whether a button chain calls the method `.0` anywhere, its `when` closures too.
struct Calls(&'static str, bool);

impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.1 |= call.method == self.0;
        visit::visit_expr_method_call(self, call);
    }
}

#[cfg(test)]
mod tests {
    use crate::gpui_lints::tests::lints_of;

    #[test]
    fn an_xsmall_kit_button_is_found_unless_it_keeps_24_px() {
        let text = r#"
fn row(cx: &mut App) -> Div {
    div()
        .child(Button::new("train").ghost().xsmall().label("Train"))
        .child(Button::new("more").xsmall().text().min_h(px(24.)).label("More"))
        .child(Input::new(&field).xsmall())
        .child(gpui_kit::component::button::Button::new(("accept", 1))
            .when(on, |button| button.primary())
            .xsmall()
            .label("Accept"))
        .child(Button::new("go").small().label("Go"))
        .children(vec![Button::new("ok").xsmall().label("OK"), Button::new("no").label("No")])
}
"#;
        assert_eq!(
            lints_of(text),
            [
                ("small_target", 4),
                ("small_target", 9),
                ("small_target", 12)
            ]
        );
    }

    /// A busy Import grew by its spinner and pushed Cancel beside it; one with an icon swaps it.
    #[test]
    fn a_loading_button_without_an_icon_is_found() {
        let text = r#"
fn footer(busy: bool) -> Div {
    div()
        .child(Button::new("import").primary().label("Import").loading(busy))
        .child(Button::new("sync").icon(icon("refresh-cw")).label("Sync").loading(busy))
        .child(Button::new("go").label("Go").when(on, |b| b.icon(icon("go"))).loading(busy))
        .child(Button::new("save").label("Save"))
}
"#;
        assert_eq!(lints_of(text), [("loading_grows", 4)]);
    }

    #[test]
    fn a_kit_button_without_a_name_is_found() {
        let text = r#"
fn row(cx: &mut App) -> Div {
    div()
        .child(Button::new("next").outline().child(h_flex().child("Next")))
        .child(Button::new("flip").icon(icon("flip")).tooltip("Flip"))
        .child(Button::new("play").when(on, |button| button.label("Play")))
        .child(Button::new("go").icon(icon("go")).accessibility_label("Go").small())
        .child(widgets::text_button("all").label("View all"))
        .child(widgets::trailing_icon(Button::new("on").outline(), "Next", "arrow-right"))
}
"#;
        assert_eq!(
            lints_of(text),
            [("unnamed_button", 4), ("unnamed_button", 5)]
        );
    }
}
