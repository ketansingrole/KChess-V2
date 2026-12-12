//! Quick Pick (⌘K, ⇧⌘P) and the interface zoom shortcuts.

use super::Harness;
use gpui_kit::test::TestWindowExt as _;

/// Wait until the best result is named `name`.
pub(super) fn wait_for_first(app: &mut Harness, name: &str) {
    app.wait_for(&format!("{name:?} as the first result"), |window, _| {
        window
            .try_find(("palette-item", 0usize))
            .is_some_and(|item| item.label() == Some(name))
    });
}

#[gpui_kit::test]
fn search_prefixes_fit_on_one_row(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    let footer = app.find("palette-prefixes").bounds();
    assert!(footer.size.height < gpui_kit::px(40.), "{footer:?}");
    app.press("escape");
    app.wait_gone("palette-prefixes");
}
