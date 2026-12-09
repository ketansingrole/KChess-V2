//! Quick Pick (⌘K, ⇧⌘P) and the interface zoom shortcuts.

use super::Harness;
use crate::pages::Page;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use serde_json::json;

/// Whether a result with this name is listed.
fn lists(app: &mut Harness, name: &str) -> bool {
    app.with_window(|window, _| {
        (0..64usize)
            .map_while(|index| window.try_find(("palette-item", index)))
            .any(|item| item.label() == Some(name))
    })
}

/// Wait until a result with this name is listed.
fn wait_until_listed(app: &mut Harness, name: &str) {
    app.wait_for(&format!("{name:?} to be listed"), |window, _| {
        !window.find_all_by_label(name).is_empty()
    });
}

/// Wait until the best result is named `name`.
pub(super) fn wait_for_first(app: &mut Harness, name: &str) {
    app.wait_for(&format!("{name:?} as the first result"), |window, _| {
        window
            .try_find(("palette-item", 0usize))
            .is_some_and(|item| item.label() == Some(name))
    });
}

pub(super) fn wait_until_closed(app: &mut Harness) {
    app.wait_for("the palette to close", |window, _| {
        window.try_find(("palette-item", 0usize)).is_none()
    });
}

/// Run a command from Quick Pick, found by its name.
fn run_command(app: &mut Harness, name: &str) {
    app.press("secondary-k");
    app.type_text(&format!(">{name}"));
    wait_for_first(app, name);
    app.press("enter");
    wait_until_closed(app);
}

/// Watch a Lichess TV channel by pasting its link, and wait for its game.
fn watch_tv(app: &mut Harness, channel: &str) {
    app.press("secondary-k");
    app.type_text(&format!("https://lichess.org/tv/{channel}"));
    wait_for_first(app, "Watch this TV channel");
    app.press("enter");
    wait_until_closed(app);
    app.find("watch-stop");
}

