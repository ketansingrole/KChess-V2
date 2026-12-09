//! Engine help and the check for a Lichess game in progress: the app follows the core's lock,
//! says why it is on, and checks again until Lichess answers.

use std::time::Duration;

use super::Harness;
use super::fake_lichess::Handle;
use crate::online::Pause;

fn pause(app: &mut Harness) -> Option<Pause> {
    app.with_window(|_, cx| crate::online::handle(cx).read(cx).pause())
}

fn allowed(app: &mut Harness) -> bool {
    app.with_window(|_, cx| crate::online::handle(cx).read(cx).assistance_allowed())
}

/// Signed in while Lichess fails the check for a game in progress.
fn check_failed(cx: &mut gpui_kit::TestAppContext) -> (Harness, Handle) {
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Tester", false, |session| session.fail_check = true);
    // The core reports the failed check before it answers, and the answer sets the retry.
    app.wait_for("the check to fail", |_, cx| {
        let state = crate::online::handle(cx).read(cx);
        state.pause() == Some(Pause::Unverified) && state.retry_set()
    });
    (app, lichess)
}

