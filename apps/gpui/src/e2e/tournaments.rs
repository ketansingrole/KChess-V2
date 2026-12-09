//! A Lichess tournament in the whole app, over the real core and the stand-in Lichess: what
//! joining, downloading an event's games, the organiser's tools (Edit, Teams, Next round, Cancel
//! event), a Swiss event's TRF and bulk pairings send to Lichess, a join made in another window,
//! and a player's tournaments on Players. The page's own behaviour (the schedule, an event's
//! standings, results and teams, its forms, and its failures) is tested in its crate,
//! `kchess-page-tournaments`, over a scripted core.

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

use super::Harness;
use super::fake_lichess::{self, ARENA, BATTLE, DONE_ARENA, ORGANISER, SWISS};

/// Opens the event `id` of `system` and waits for its details.
fn open_event(app: &mut Harness, system: &'static str, id: &str) {
    let id = id.to_string();
    app.with_window(move |window, cx| {
        crate::pages::tournaments::open_event(system, &id, window, cx)
    });
}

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
    app.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
        window
            .try_find(id)
            .is_some_and(|element| element.label() == Some(label))
    });
}

