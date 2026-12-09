//! Openings, browsed and drilled offline: the names come with the app, only the explorer's
//! statistics need a Lichess account. The page alone is tested in its crate
//! (`kchess-page-openings`); here are what needs the whole app: the openings kept over a
//! restart, the lines trained on Practice, analysed and opened from Quick Pick, and the explorer
//! over a stand-in Lichess.

use super::Harness;
use crate::pages::Page;

fn openings(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Openings");
    app
}

const KIESERITZKY: &str = "King's Gambit Accepted: Kieseritzky Gambit";

/// Search for the Kieseritzky Gambit and open it.
pub(super) fn open_kieseritzky(app: &mut Harness) {
    app.click_label("Search openings");
    app.type_text("kieseritzky");
    app.click(format!("result-{KIESERITZKY}"));
    assert_eq!(app.find("opening-title").label(), Some(KIESERITZKY));
}

/// Scroll the list of openings, down and then back up, until `id` is in view.
fn reveal(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::test::TestWindowExt as _;
    let id = id.into();
    for step in (0..40).map(|_| -300.).chain((0..80).map(|_| 300.)) {
        if app.shows(id.clone()) {
            return;
        }
        app.with_window(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(step));
            window.scroll("openings", gpui_kit::ScrollDelta::Pixels(by), cx);
        });
    }
    app.find(id);
}

/// Wait until the status banner's title begins with `title`.
fn wait_for_status(app: &mut Harness, title: &str) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("a status beginning {title:?}"), |window, _| {
        window
            .try_find("status-banner")
            .is_some_and(|banner| banner.label().is_some_and(|label| label.starts_with(title)))
    });
}

/// The library as the core has it, once the study was saved to it.
fn loop_until_saved(app: &mut Harness) -> String {
    let core = app
        .cx
        .update(|cx| cx.global::<crate::core::AppCore>().bridge.clone());
    let mut shown = String::new();
    app.wait_for("the study to be saved", |_, _| {
        shown = core
            .request_now(kchess_contracts::calls::Library {})
            .map(|library| serde_json::json!(library).to_string())
            .unwrap_or_default();
        shown.contains("King's Gambit")
    });
    shown
}

/// White's moves of the King's Gambit, 1. e4 e5 2. f4, with Black's reply between them.
fn play_kings_gambit(app: &mut Harness) {
    app.click_square("e2", true);
    app.click_square("e4", true);
    wait_for_status(app, "e4");
    app.wait_for("Black's reply", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("show-move")
            .is_some_and(|show| show.disabled() != Some(true))
    });
    app.click_square("f2", true);
    app.click_square("f4", true);
    wait_for_status(app, "End of this line");
}

/// The panel's line on the schedule, once it reads `text`.
fn wait_for_schedule(app: &mut Harness, text: &str) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("the schedule to read {text:?}"), |window, _| {
        window
            .try_find("repertoire-due")
            .is_some_and(|due| due.label() == Some(text))
    });
}

