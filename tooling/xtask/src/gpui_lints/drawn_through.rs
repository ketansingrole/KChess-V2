//! What `render` draws through: the methods of its own type it calls on `self`, in any file of
//! its crate, held to `render`'s rules.

use super::*;

/// One method of an impl block in the app's sources, for following `render` into the methods
/// it draws through.
struct Method<'a> {
    file: usize,
    /// The crate's source folder and the type, which name the impl's `self`.
    owner: (String, String),
    item: &'a syn::ImplItemFn,
    /// Read by `Lints` itself: a view's `render`, or a `render_*` part.
    draws: bool,
}

/// The methods of every impl block in `file`, outside tests, but `Render`'s own `render`'s
/// siblings (`layout`), which `render` never calls as `self.…`.
struct Impls<'a, 'f> {
    file: usize,
    folder: &'f str,
    found: &'f mut Vec<Method<'a>>,
}

impl<'a> Visit<'a> for Impls<'a, '_> {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if !is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        if is_test(&item.attrs) {
            return;
        }
        let syn::Type::Path(owner) = &*item.self_ty else {
            return;
        };
        let Some(owner) = owner.path.segments.last() else {
            return;
        };
        let view = item.trait_.as_ref().is_some_and(|(path, _)| {
            path.segments
                .last()
                .is_some_and(|last| last.ident == "Render" || last.ident == "RenderOnce")
        });
        for inner in &item.items {
            if let syn::ImplItem::Fn(function) = inner
                && !is_test(&function.attrs)
            {
                let name = function.sig.ident.to_string();
                if view && name != "render" {
                    continue;
                }
                self.found.push(Method {
                    file: self.file,
                    owner: (self.folder.to_string(), owner.ident.to_string()),
                    item: function,
                    draws: if view {
                        true
                    } else {
                        name.starts_with("render_")
                    },
                });
            }
        }
    }
}

/// The methods a body calls on its own `self` (`self.chat_dock(cx)`), where they run while it
/// does: outside listeners and async blocks.
struct SelfCalls {
    borrowed: bool,
    names: Vec<String>,
}

impl<'ast> Visit<'ast> for SelfCalls {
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

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(&*call.receiver, syn::Expr::Path(path) if path.path.is_ident("self")) {
            self.names.push(call.method.to_string());
        }
        visit::visit_expr_method_call(self, call);
    }
}

/// What `render`, and the `render_*` parts, draw through: the methods of their own type they
/// call on `self`, in any file of the crate, and those those call, which are held to `render`'s
/// rules. The Online page's `chat_dock`, which `render` drew through `game_view`, marked the
/// chat read while drawing it. Each finding names the file it is in (`files`' index).
pub(super) fn drawn_through(files: &[(&str, &syn::File)]) -> Vec<(usize, Finding)> {
    let mut methods = Vec::new();
    for (index, (path, file)) in files.iter().enumerate() {
        let folder = APP_SOURCES
            .iter()
            .find(|dir| path.starts_with(*dir))
            .copied()
            .unwrap_or_default();
        Impls {
            file: index,
            folder,
            found: &mut methods,
        }
        .visit_file(file);
    }
    let mut by_name: std::collections::HashMap<(&(String, String), String), Vec<usize>> =
        std::collections::HashMap::new();
    for (index, method) in methods.iter().enumerate() {
        by_name
            .entry((&method.owner, method.item.sig.ident.to_string()))
            .or_default()
            .push(index);
    }
    // Each method drawn through, by the `render` or part it is first reached from.
    let mut reached: Vec<Option<String>> = vec![None; methods.len()];
    let mut queue: Vec<usize> = (0..methods.len()).filter(|&i| methods[i].draws).collect();
    while let Some(at) = queue.pop() {
        let method = &methods[at];
        let from = reached[at]
            .clone()
            .unwrap_or_else(|| method.item.sig.ident.to_string());
        let mut calls = SelfCalls {
            borrowed: borrows_self(&method.item.sig),
            names: Vec::new(),
        };
        calls.visit_block(&method.item.block);
        for name in calls.names {
            for &callee in by_name.get(&(&method.owner, name)).into_iter().flatten() {
                if !methods[callee].draws && reached[callee].is_none() {
                    reached[callee] = Some(from.clone());
                    queue.push(callee);
                }
            }
        }
    }
    let mut found = Vec::new();
    for (method, from) in methods.iter().zip(reached) {
        let Some(from) = from else {
            continue;
        };
        let mut lints = Lints::default();
        InRender {
            lints: &mut lints,
            borrowed: borrows_self(&method.item.sig),
        }
        .visit_block(&method.item.block);
        let name = &method.item.sig.ident;
        found.extend(lints.found.into_iter().map(|finding| {
            let message = format!("{} (`{name}` is drawn by `{from}`)", finding.message);
            (method.file, Finding { message, ..finding })
        }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpui_lints::tests::lints_of;

    #[test]
    fn what_render_draws_through_is_read_as_render() {
        let text = r#"
impl Render for Online {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = self.games.iter().map(|game| self.row(game, cx)).collect();
        div().children(rows).child(self.game_view(cx))
    }
}
impl Online {
    fn game_view(&mut self, cx: &mut Context<Self>) -> Div {
        div().children(self.chat_dock(cx))
    }
    fn chat_dock(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        self.chat_read = 3;
        None
    }
    fn row(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        self.board.update(cx, |board, cx| board.show(game, cx));
        div()
    }
    fn open_chat(&mut self, cx: &mut Context<Self>) {
        self.chat_read = 0;
        cx.notify();
    }
}
impl Lobby {
    fn chat_dock(&mut self) {
        self.chat_read = 1;
    }
}
"#;
        assert_eq!(
            lints_of(text),
            [("assign_in_render", 13), ("update_in_render", 17)]
        );
        let found = lint(text).expect("the snippet parses");
        assert!(
            found[0]
                .message
                .ends_with("(`chat_dock` is drawn by `render`)"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn a_method_drawn_through_is_found_in_another_file_of_its_crate() {
        let view = r#"
impl Render for Online {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(self.chat_dock(cx))
    }
}
"#;
        let chat = r#"
impl Online {
    fn chat_dock(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        // gpui-lints: allow(notify_in_render) the fault this test allows
        cx.notify();
        self.chat_read = 3;
        None
    }
}
"#;
        let parse = |text| syn::parse_file(text).expect("the snippet parses");
        let (view, chat) = (parse(view), parse(chat));
        let in_crate = |path| -> Vec<(usize, &'static str, usize)> {
            drawn_through(&[("apps/gpui/src/online.rs", &view), (path, &chat)])
                .into_iter()
                .map(|(file, finding)| (file, finding.lint, finding.line))
                .collect()
        };
        // The allow is read where `check` reads the file; `drawn_through` finds both.
        assert_eq!(
            in_crate("apps/gpui/src/online/chat.rs"),
            [(1, "notify_in_render", 5), (1, "assign_in_render", 6)]
        );
        // Another crate's `Online` is another type.
        assert!(in_crate("crates/kchess-ui/src/online.rs").is_empty());
    }

    #[test]
    fn the_parts_render_draws_through_are_read_as_render() {
        let text = r#"
impl Rush {
    fn render_stage(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let storm = self.stats.update(cx, |stats, cx| stats.storm_panel(cx));
        self.drawn = true;
        div().child(storm).into_any_element()
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.stats.update(cx, |stats, cx| stats.reset(cx));
        self.drawn = false;
        cx.notify();
    }
}
"#;
        assert_eq!(
            lints_of(text),
            [("update_in_render", 4), ("assign_in_render", 5)]
        );
    }
}
