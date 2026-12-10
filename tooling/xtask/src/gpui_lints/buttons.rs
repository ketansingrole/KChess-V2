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
        let has = |name: &str| methods.iter().any(|method| *method == name);
        if has("small")
            && has("icon")
            && !has("label")
            && !has("child")
            && !has("children")
            && !has("with_size")
            && !has("size")
        {
            for method in methods.iter().filter(|method| **method == "small") {
                self.report(
                    method.span(),
                    "small_icon_button",
                    "an icon-only button made `.small()` is a 24 px target, under the 28 px the \
                     HIG gives a desktop control: give it `.size(widgets::ICON_TARGET)`, which \
                     keeps the small icon in a 28 px button",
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
