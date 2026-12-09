//! The window and its sidebar.

use super::Harness;
use gpui_kit::test::TestQueryExt as _;

/// Quitting during a real-time Lichess game asks first: its clock keeps running on Lichess.
#[gpui_kit::test]
fn quitting_during_a_live_game_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.wait_for("the startup check to finish", |_, cx| {
        crate::online::handle(cx).read(cx).phase != crate::online::Phase::Checking
    });
    // The phase is set where the key is pressed: a later snapshot of the core's replaces it.
    app.with_window(|window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        crate::online::handle(cx).update(cx, |online, cx| {
            online.set_phase(kchess_domain::online_game::model::GamePhase::Playing, cx)
        });
        assert!(crate::online::handle(cx).read(cx).live_game_on(), "on");
        window.press("secondary-q", cx);
    });
    app.cx.run_until_parked();
    assert!(app.cx.has_pending_prompt(), "asked before quitting");
    app.cx.simulate_prompt_answer("Cancel");
    app.cx.run_until_parked();
    assert!(!app.cx.has_pending_prompt());
    // Still open.
    app.open("Home");
    app.find("home-play");
}

