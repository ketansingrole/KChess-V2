//! The Teams page in the whole app, over the real core and `fake_lichess`: the account's teams
//! and messages read from Lichess once it signed in, and a request to join that reaches Lichess
//! with its message. The page's own behaviour (searching, a team's lists, joining, leaving and a
//! leader's tools, and its failures) is tested in its crate, `kchess-page-teams`, over a
//! scripted core.

use super::Harness;
use super::fake_lichess::{self, QUIET_TEAM};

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
fn wait_for_label(app: &mut Harness, id: (&'static str, usize), label: &str) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
        window
            .try_find(id)
            .is_some_and(|element| element.label() == Some(label))
    });
}

/// Scroll the page, down and then back up, until `id` is in view: a team's lists run past the
/// window's height.
fn reveal(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::test::TestWindowExt as _;
    let id = id.into();
    // Drawn first, wherever it lies: the team's lists arrive after the page opens.
    let drawn = id.clone();
    app.wait_for(&format!("{drawn:?} drawn"), |window, _| {
        window.try_find(drawn.clone()).is_some()
    });
    for step in (0..30).map(|_| -300.).chain((0..60).map(|_| 300.)) {
        if app.shows(id.clone()) {
            return;
        }
        app.with_window(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(step));
            window.scroll("teams-page", gpui_kit::ScrollDelta::Pixels(by), cx);
        });
    }
    app.find(id);
}

/// Scroll `id` into view and click it. Notifications in the window's corner cover a row's
/// buttons and go only after a while, which the test's clock never reaches, so they are closed
/// once `id` is in place, just before the click. Closed before scrolling, one that came after
/// took the click meant for a member's Remove on Windows (2026-12-01).
fn click(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::component::WindowExt as _;
    let id = id.into();
    reveal(app, id.clone());
    app.with_window(|window, cx| window.clear_notifications(cx));
    app.cx.run_until_parked();
    app.click(id);
}

fn open_team(app: &mut Harness, id: &str) {
    let id = id.to_string();
    app.with_window(move |window, cx| crate::pages::teams::open_team(&id, window, cx));
}

