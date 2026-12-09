//! Lichess beyond playing, on the pages that show it: the puzzles failed on Lichess played
//! again, a puzzle race's results, private notes about a player, bookmarks added and removed,
//! and the games the account imported. Each test reads what the app asked `fake_lichess`.

use super::Harness;
use super::fake_lichess::{self, LINKED_PUZZLE, RACE, RIVAL};
use crate::pages::Page;
use crate::pages::history::HistoryPage;
use crate::pages::puzzles::Tab;
use gpui_kit::test::TestWindowExt as _;

/// Waits until a write starting with `start` and holding each of `parts` reached Lichess.
fn wait_for_write(app: &mut Harness, lichess: &fake_lichess::Handle, start: &str, parts: &[&str]) {
    app.wait_for(&format!("{start} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(start) && parts.iter().all(|part| write.contains(part)))
    });
}

/// Waits until the element `id` reads `label`.
fn wait_for_label(app: &mut Harness, id: impl Into<gpui_kit::ElementId>, label: &str) {
    let id = id.into();
    app.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
        window
            .try_find(id.clone())
            .is_some_and(|element| element.label() == Some(label))
    });
}

/// Signing in leaves notifications in the window's corner, which go after a while; the test's
/// clock stands still, so they are closed before a click near them.
fn clear_notifications(app: &mut Harness) {
    use gpui_kit::component::WindowExt as _;
    app.with_window(|window, cx| window.clear_notifications(cx));
}

/// A note about a player is written to Lichess and listed first.
#[gpui_kit::test]
fn a_note_about_a_player_is_saved_on_lichess(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Players");
    app.with_window(|window, cx| {
        let page = crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("Players");
        page.update(cx, |page, cx| page.show_player(RIVAL, window, cx));
    });
    app.wait_for("the notes read", |_, cx| {
        crate::shell::view::<crate::pages::players::PlayersPage>(cx)
            .is_some_and(|page| page.read(cx).notes_read())
    });
    clear_notifications(&mut app);
    app.click("players-note-add");
    app.fill_in_dialog("Note", "Plays the London every time");
    app.click("players-note-save");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/user/{RIVAL}/note"),
        &["text=Plays+the+London+every+time"],
    );
    wait_for_label(
        &mut app,
        ("players-note", 0usize),
        "Plays the London every time",
    );
}

