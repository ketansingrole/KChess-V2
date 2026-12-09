//! The GPUI mistakes that compile and then fail at run time,
//! found in the app's sources as Zed's dylint lints find them in its own (`tooling/lints` there):
//! `cargo xtask lints`, and in `check-fast` when an app source changed; CI runs it as a test.
//!
//! Read from the syntax, not the types: Zed's lints run inside rustc on a pinned nightly with its
//! private crates, which would build the whole workspace a second time in CI. A view's `render` is
//! known by its trait (`impl Render for …`, `impl RenderOnce for …`), and the parts it draws
//! through by their name (`fn render_moves`, in any other impl); what a closure or an async block
//! in them does runs later, so it is left alone, as GPUI allows.
//!
//! - `notify_in_render`: `cx.notify()` in `render` asks for another frame every frame.
//! - `update_in_render`: `entity.update(cx, …)` in `render` changes state while drawing it.
//! - `assign_in_render`: `self.field = …` in `render` changes the view's own state while drawing
//!   it: Home once made a new board there whenever a key it formatted every frame changed. So do
//!   `self.field.retain(…)` (and `insert`, `take`, `get_or_insert_with`…) and
//!   `mem::take(&mut self.field)`.
//! - `blocking_in_render`: the disk, a process or a sleep in `render` stops every window.
//! - `reentrant_update`: `x.update(cx, |…| x.update(…))` borrows the entity twice: GPUI panics.
//! - `unlogged_failure`: a failure's message reaches the page (`Err(cause) => this.error =
//!   Some(cause.message)`) but not the log, so a reported failure leaves no trace in the
//!   diagnostics. Show it through `Loading` or `loading::failure`, which log it too.
//! - `dropped_failure`: a core call's answer whose failure is thrown away, neither shown nor
//!   logged (`answer.ok()`, `if let Ok(x) = answer` with no `else`, `let _ = answer.await`, an
//!   `Err(_)` arm): the page keeps what it showed and nobody learns why. Log it
//!   (`.warn_on_err()`, `loading::failure`) or show it through `Loading`.
//! - `small_target`: a GPUI Kit button made `.xsmall()` is 20 px tall, under the 24 px a target
//!   needs (WCAG 2.5.8) and the layout audit holds; it only fails there in a state the audit
//!   draws. Use `.small()`, or `widgets::text_button` (xsmall with a 24 px `min_h`).
//! - `unnamed_button`: a GPUI Kit button with neither `.label` nor `.accessibility_label` has no
//!   name for a screen reader, whatever it draws: text as a child names nothing, and a tooltip
//!   only describes. `widgets::trailing_icon` names one whose icon follows its text.
//! - `loading_grows`: a GPUI Kit button with `.loading(…)` and no `.icon(…)` grows by a spinner
//!   while it is busy, moving what is beside it (Cancel beside Import, a dialog's whole footer).
//!   With an icon, the spinner takes the icon's place: give it one.
//! - `unguarded_answer`: a detached task that asks the core and writes its answer into the view
//!   with no guard (`Loading`, `Live`, `runs::Records`, an epoch or turn checked with
//!   `is_current`/`is_latest`) lets an earlier, slower answer overwrite a later one: open game 1,
//!   then game 2, and game 1 lands on the board (#715 fixed seven such races). Load through one
//!   of them, or keep the task where the next request drops it (`Epoch::hold`, `Loading::hold`,
//!   or a field it replaces), which cancels the superseded one too.
//! - `ignored_update`: `let _ = page.update(cx, …)` throws a weak entity's answer away the way
//!   `let _ =` would throw away any other failure; the closed view's `Err` is the one result that
//!   may go unread, and `.ok()` says so (AGENTS.md). An entity's own `update` returns its
//!   closure's value, which `let _ =` has no reason to drop.
//! - `icon_per_label`: one label, one icon, across the app: Follow player was a plus on one page
//!   and a person-plus on another, Reconnect a link on four and a sign-in arrow on two. A label
//!   that names a different action on one page says so on the line before (`allow`).
//!
//! `render` is read with every method of its type it calls on `self`, in any file of its crate,
//! and the methods those call (`drawn_through`): a helper `render` draws through is held to its
//! rules. A closure in them that names a borrowed `self` runs while they do (a listener is
//! `'static`, so it cannot borrow the view), and is read too.
//!
//! A line that must stay says why on the line before: `// gpui-lints: allow(<lint>) <reason>`.

mod buttons;
mod drawn_through;
mod dropped_failure;
mod icon_per_label;
mod motion;
mod render;
mod unguarded_answer;
mod unlogged_failure;
mod updates;

use std::path::Path;

use proc_macro2::Span;
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};

use crate::members::APP_SOURCES;
use crate::util::Result;
use drawn_through::drawn_through;
use dropped_failure::is_core_call;
use icon_per_label::{Labelled, literal, mixed_icons};
use render::{InRender, borrows_self, names_self};
use unguarded_answer::AsksCore;
use unlogged_failure::{failures, logs};
use updates::{SameUpdate, is_update, receiver};

/// What one lint found: where, which lint, and what to do instead.
#[derive(Debug, PartialEq)]
struct Finding {
    line: usize,
    lint: &'static str,
    message: String,
}

/// Every finding in `text`, a file of the app's sources, with what its views draw through;
/// tests and test modules are left out.
#[cfg(test)]
fn lint(text: &str) -> std::result::Result<Vec<Finding>, String> {
    let file = syn::parse_file(text).map_err(|cause| cause.to_string())?;
    let (mut found, _) = read(&file, text);
    let lines: Vec<&str> = text.lines().collect();
    found.extend(
        drawn_through(&[("", &file)])
            .into_iter()
            .map(|(_, finding)| finding)
            .filter(|finding| !allowed(&lines, finding.line, finding.lint)),
    );
    found.sort_by_key(|finding| finding.line);
    Ok(found)
}

/// `file`'s own findings, and the labelled buttons `icon_per_label` compares across files.
fn read(file: &syn::File, text: &str) -> (Vec<Finding>, Vec<Labelled>) {
    let mut lints = Lints::default();
    lints.visit_file(file);
    let lines: Vec<&str> = text.lines().collect();
    let found = lints
        .found
        .into_iter()
        .filter(|finding| !allowed(&lines, finding.line, finding.lint))
        .collect();
    let labelled = lints
        .labelled
        .into_iter()
        .filter(|button| !allowed(&lines, button.line, "icon_per_label"))
        .collect();
    (found, labelled)
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let path = attr.path();
        path.is_ident("test")
            || path
                .segments
                .last()
                .is_some_and(|last| last.ident == "test")
            || (path.is_ident("cfg")
                && attr
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|ident| ident == "test"))
    })
}

/// The expressions a macro's body lists (`vec![a, b]`, `format!("{}", x)`), which `syn` leaves
/// as tokens: views build children in `vec![…]`, and a mistake there is the same mistake.
fn macro_exprs(mac: &syn::Macro) -> Vec<syn::Expr> {
    use syn::parse::Parser as _;
    syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
        .parse2(mac.tokens.clone())
        .map(|exprs| exprs.into_iter().collect())
        .unwrap_or_default()
}

fn is_icon(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Call(call) => matches!(&*call.func, syn::Expr::Path(path)
            if path.path.segments.last().is_some_and(|last| last.ident == "icon" || last.ident.to_string().ends_with("_icon"))),
        syn::Expr::Path(path) => path.path.is_ident("glyph"),
        _ => false,
    }
}

fn line(span: Span) -> usize {
    span.start().line
}

/// The whole file: views' `render`s, and every `update` for its reentrancy.
#[derive(Default)]
struct Lints {
    found: Vec<Finding>,
    /// Whether the function being read asks the core anywhere: its answer may be awaited in a
    /// task spawned after the call was made.
    asks_core: bool,
    /// The links of the button chains already judged (`button`), by where their method is.
    judged: std::collections::HashSet<(usize, usize)>,
    /// The kit buttons whose label and icon are both written out, for `icon_per_label`.
    labelled: Vec<Labelled>,
}

impl Lints {
    fn report(&mut self, span: Span, lint: &'static str, message: impl Into<String>) {
        self.found.push(Finding {
            line: line(span),
            lint,
            message: message.into(),
        });
    }

    fn motion(&mut self, sig: &syn::Signature, block: &syn::Block) {
        for span in motion::unreduced(sig, block) {
            self.report(
                span,
                "unreduced_motion",
                "frame after frame with no `reduce_motion` read: hold the motion at its end \
                 while `cx.reduce_motion()`, as `widgets::progress_bar`'s glide does",
            );
        }
    }
}

impl<'ast> Visit<'ast> for Lints {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test(&item.attrs) {
            self.dropped(&item.block);
            self.motion(&item.sig, &item.block);
            let outer = self.asks_core;
            let mut asks = AsksCore(false);
            asks.visit_block(&item.block);
            self.asks_core = asks.0;
            visit::visit_item_fn(self, item);
            self.asks_core = outer;
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !is_test(&item.attrs) {
            self.dropped(&item.block);
            self.motion(&item.sig, &item.block);
            let outer = self.asks_core;
            let mut asks = AsksCore(false);
            asks.visit_block(&item.block);
            self.asks_core = asks.0;
            visit::visit_impl_item_fn(self, item);
            self.asks_core = outer;
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if is_test(&item.attrs) {
            return;
        }
        let view = item.trait_.as_ref().and_then(|(path, _)| {
            let last = path.segments.last()?;
            (last.ident == "Render" || last.ident == "RenderOnce").then_some(())
        });
        for inner in &item.items {
            if let syn::ImplItem::Fn(function) = inner {
                let name = function.sig.ident.to_string();
                let draws = match view {
                    Some(()) => name == "render",
                    None => name.starts_with("render_"),
                };
                if draws {
                    let mut render = InRender {
                        lints: self,
                        borrowed: borrows_self(&function.sig),
                    };
                    render.visit_block(&function.block);
                }
            }
        }
        visit::visit_item_impl(self, item);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        // `widgets::trailing_icon(button, label, glyph)` names the button it is given.
        if let syn::Expr::Path(path) = &*call.func
            && path
                .path
                .segments
                .last()
                .is_some_and(|last| last.ident == "trailing_icon")
            && let Some(syn::Expr::MethodCall(button)) = call.args.first()
        {
            self.button(button, true);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.button(call, false);
        if SPACING.contains(&call.method.to_string().as_str())
            && call.args.first().is_some_and(is_literal_px)
        {
            self.report(
                call.method.span(),
                "literal_spacing",
                "a space written by hand: use the step of `kchess_ui::space` named for it, or a \
                 constant worked out from what it lines up with",
            );
        }
        if is_update(call)
            && let Some(syn::Expr::Closure(closure)) = call.args.iter().nth(1)
        {
            let entity = receiver(&call.receiver);
            let mut nested = SameUpdate {
                entity: &entity,
                found: Vec::new(),
            };
            nested.visit_expr(&closure.body);
            for span in nested.found {
                self.report(
                    span,
                    "reentrant_update",
                    format!(
                        "`{entity}` is updated inside its own `update`: GPUI panics on the second \
                         borrow. Use the closure's own entity and `cx`"
                    ),
                );
            }
        }
        if call.method == "detach" {
            self.detached(call);
        }
        if call.method == "text_size"
            && let Some(syn::Expr::Call(size)) = call.args.first()
            && let syn::Expr::Path(function) = &*size.func
            && function.path.is_ident("px")
            && matches!(size.args.first(), Some(syn::Expr::Lit(_)))
        {
            self.report(
                call.method.span(),
                "raw_text_size",
                "a text size written out drifts from the same role's size on other pages: use \
                 `theme::font` (BODY, SMALL, TITLE, HEADING…), or add a step to it",
            );
        }
        if call.method == "size"
            && is_icon(&call.receiver)
            && let Some(syn::Expr::Call(size)) = call.args.first()
            && let syn::Expr::Path(function) = &*size.func
            && function.path.is_ident("px")
            && matches!(size.args.first(), Some(syn::Expr::Lit(_)))
        {
            self.report(
                call.method.span(),
                "raw_icon_size",
                "an icon's size written out drifts from the same role's icon on other pages: use \
                 `theme::icon_size` (SMALL, MEDIUM, NAV…), or add a step to it",
            );
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for expr in macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let syn::Pat::Wild(_) = &local.pat
            && let Some(init) = &local.init
            && let syn::Expr::MethodCall(call) = &*init.expr
            && is_update(call)
        {
            self.report(
                local.span(),
                "ignored_update",
                "`let _ =` throws the update's result away: a view that may have closed is \
                 `.ok()`, which says its `Err` alone may go unread",
            );
        }
        visit::visit_local(self, local);
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.unlogged(&arm.pat, |read| read.visit_expr(&arm.body));
        visit::visit_arm(self, arm);
    }

    fn visit_expr_if(&mut self, branch: &'ast syn::ExprIf) {
        if let syn::Expr::Let(binding) = &*branch.cond {
            self.unlogged(&binding.pat, |read| read.visit_block(&branch.then_branch));
        }
        visit::visit_expr_if(self, branch);
    }
}

const SPACING: &[&str] = &[
    "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr", "gap",
    "gap_x", "gap_y",
];

fn is_literal_px(expr: &syn::Expr) -> bool {
    let is_number = |expr: &syn::Expr| match expr {
        syn::Expr::Lit(_) => true,
        syn::Expr::Unary(negative) => matches!(*negative.expr, syn::Expr::Lit(_)),
        _ => false,
    };
    if let syn::Expr::Unary(negative) = expr {
        return is_literal_px(&negative.expr);
    }
    let syn::Expr::Call(call) = expr else {
        return false;
    };
    let syn::Expr::Path(function) = &*call.func else {
        return false;
    };
    function
        .path
        .segments
        .last()
        .is_some_and(|last| last.ident == "px")
        && call.args.first().is_some_and(is_number)
}

/// Whether the line before `line` of `lines` allows `lint` there.
fn allowed(lines: &[&str], line: usize, lint: &str) -> bool {
    let marker = format!("gpui-lints: allow({lint})");
    (line >= 2)
        .then(|| lines.get(line - 2))
        .flatten()
        .is_some_and(|before| before.contains(&marker))
}

/// Whether `path` holds only tests.
fn is_test_file(path: &str) -> bool {
    path.contains("/e2e/") || path.contains("/tests/") || path.ends_with("/tests.rs")
}

/// Every finding in `repo`'s app sources, as `path:line: lint: message`: `cargo xtask lints`.
pub fn check(repo: &Path) -> Result {
    let mut files = Vec::new();
    for dir in APP_SOURCES {
        crate::util::sources_under(repo, dir, &mut files)?;
    }
    let mut found = Vec::new();
    let mut labelled = Vec::new();
    let mut parsed = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let file = syn::parse_file(text).map_err(|cause| format!("{path}: {cause}"))?;
        let (findings, buttons) = read(&file, text);
        labelled.extend(buttons.into_iter().map(|button| (path.clone(), button)));
        found.extend(findings.into_iter().map(|finding| {
            format!(
                "{path}:{}: {}: {}",
                finding.line, finding.lint, finding.message
            )
        }));
        parsed.push((path.as_str(), text.as_str(), file));
    }
    let syntax: Vec<(&str, &syn::File)> =
        parsed.iter().map(|(path, _, file)| (*path, file)).collect();
    for (index, finding) in drawn_through(&syntax) {
        let (path, text, _) = &parsed[index];
        let lines: Vec<&str> = text.lines().collect();
        if !allowed(&lines, finding.line, finding.lint) {
            found.push(format!(
                "{path}:{}: {}: {}",
                finding.line, finding.lint, finding.message
            ));
        }
    }
    found.extend(mixed_icons(&labelled));
    if found.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} GPUI mistake{} (tooling/xtask/src/gpui_lints.rs):\n{}",
        found.len(),
        if found.len() == 1 { "" } else { "s" },
        found.join("\n")
    ))
}

/// Whether a change to `file` can add a finding: an app source.
pub fn reads(file: &str) -> bool {
    file.ends_with(".rs") && APP_SOURCES.iter().any(|dir| file.starts_with(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn lints_of(text: &str) -> Vec<(&'static str, usize)> {
        lint(text)
            .expect("the snippet parses")
            .into_iter()
            .map(|finding| (finding.lint, finding.line))
            .collect()
    }

    #[test]
    fn a_space_written_by_hand_is_refused_and_one_worked_out_is_not() {
        let text = r#"
fn row(picture: Pixels) -> Div {
    div()
        .p(px(14.))
        .gap(kchess_ui::space::S)
        .ml(px(-8.))
        .mr(-px(3.))
        .pl(picture + kchess_ui::space::S)
        .w(px(120.))
}
"#;
        assert_eq!(
            lints_of(text),
            [
                ("literal_spacing", 4),
                ("literal_spacing", 6),
                ("literal_spacing", 7)
            ]
        );
    }

    #[test]
    fn tests_and_lines_allowed_with_a_reason_are_left_alone() {
        let text = r#"
impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // gpui-lints: allow(blocking_in_render) a fixed file the system keeps in memory
        let theme = std::fs::read("x");
        // gpui-lints: allow(update_in_render) another lint's reason is none for this one
        cx.notify();
        div()
    }
}
#[cfg(test)]
mod tests {
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            cx.notify();
            std::fs::read("x");
        }
    }
}
#[gpui_kit::test]
fn a_test(cx: &mut TestAppContext) {
    board.update(cx, |_, cx| board.update(cx, |_, _| {}));
}
"#;
        assert_eq!(lints_of(text), [("notify_in_render", 7)]);
    }

    #[test]
    fn a_module_is_read_unless_it_is_a_test_module_and_a_feature_is_no_test() {
        let text = r#"
mod views {
    impl Render for Board {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            cx.notify();
        }
    }
}
#[cfg(feature = "bench")]
impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        cx.notify();
    }
}
"#;
        assert_eq!(
            lints_of(text),
            [("notify_in_render", 5), ("notify_in_render", 12)]
        );
    }

    #[test]
    fn a_text_size_written_out_is_found() {
        let text = r#"
fn heading(size: Pixels) -> Div {
    div()
        .child(div().text_size(px(18.)).child("Team"))
        .child(div().text_size(font::HEADING).child("Event"))
        .child(div().text_size(size * 2.).child("Board"))
        .child(div().text_size(px(size.0)).child("Badge"))
}
"#;
        assert_eq!(lints_of(text), [("raw_text_size", 4)]);
    }

    #[test]
    fn an_icon_size_written_out_is_found() {
        let text = r#"
fn row(glyph: Icon, size: Pixels) -> Div {
    div()
        .child(icon("info").size(px(13.)))
        .child(glyph.size(px(18.)))
        .child(icon("info").size(icon_size::SMALL))
        .child(div().size(px(10.)))
        .child(icon("info").size(size))
}
"#;
        assert_eq!(lints_of(text), [("raw_icon_size", 4), ("raw_icon_size", 5)]);
    }

    #[test]
    fn test_files_are_known_by_their_path() {
        assert!(is_test_file("apps/gpui/src/e2e/shell.rs"));
        assert!(is_test_file("crates/kchess-core/tests/core/lichess.rs"));
        assert!(is_test_file("crates/kchess-ui/src/widgets/tests.rs"));
        assert!(!is_test_file("crates/kchess-ui/src/widgets/panel.rs"));
    }

    /// A whole tree: a mistake in an app source is reported with its path and line, and the same
    /// mistake in a test file is not.
    #[test]
    fn a_tree_is_checked_but_its_tests() {
        let repo = tempfile::tempdir().expect("a scratch tree");
        for dir in APP_SOURCES {
            std::fs::create_dir_all(repo.path().join(dir)).expect("a source folder");
        }
        let view = "impl Render for V {\n    fn render(&mut self, cx: &mut Context<Self>) {\n        cx.notify();\n    }\n}\n";
        std::fs::create_dir_all(repo.path().join("apps/gpui/src/e2e")).expect("e2e");
        std::fs::write(repo.path().join("apps/gpui/src/e2e/probe.rs"), view).expect("a test");
        assert_eq!(check(repo.path()), Ok(()));
        std::fs::write(repo.path().join("crates/kchess-ui/src/view.rs"), view).expect("a view");
        let found = check(repo.path()).expect_err("the view's notify");
        assert!(
            found.contains("1 GPUI mistake ")
                && found.contains("crates/kchess-ui/src/view.rs:3: notify_in_render: "),
            "{found}"
        );
    }

    /// The app keeps every rule: a finding fails here with its file and line.
    #[test]
    fn the_app_keeps_the_gpui_rules() {
        check(&crate::util::root()).unwrap_or_else(|found| panic!("{found}"));
    }

    #[test]
    fn only_app_sources_are_read() {
        assert!(reads("apps/gpui/src/shell.rs"));
        assert!(reads("crates/kchess-ui-board/src/board/mod.rs"));
        assert!(!reads("crates/kchess-core/src/core.rs"));
        assert!(!reads("apps/gpui/Cargo.toml"));
    }
}
