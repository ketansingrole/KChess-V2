//! Play on Lichess beyond a seek, against the stand-in (`fake_lichess`): Lichess's computer from
//! the form, a game link made, copied and cancelled, a challenge opened by its link, time given
//! to the opponent and the bots online challenged.

use super::Harness;
use super::fake_lichess::{GAME_LINK, Handle};

fn writes(lichess: &Handle) -> Vec<String> {
    lichess.lock().writes.clone()
}

/// Wait until Lichess has been sent `write`.
fn wait_for_write(app: &mut Harness, lichess: &Handle, write: &str) {
    app.wait_for(&format!("{write:?} to reach Lichess"), |_, _| {
        writes(lichess).iter().any(|sent| sent == write)
    });
}

/// Click Accept on the first challenge, then wait until Lichess has been sent its accept. Windows
/// CI once waited 30 s with Accept still shown and no accept sent nor refused (run 46799733551),
/// so a timeout says whether the click started the accept and what the app still waits on.
fn accept_first_challenge(app: &mut Harness, lichess: &Handle, write: &str) {
    app.click(("challenge-accept", 0usize));
    app.wait_for_explained(
        &format!("{write:?} to reach Lichess"),
        |_, _| writes(lichess).iter().any(|sent| sent == write),
        |_, cx| {
            let online = crate::online::handle(cx).read(cx);
            let listed: Vec<&str> = online.challenges.iter().map(|c| c.id.as_str()).collect();
            format!(
                "accept in flight for {:?}; challenges listed {listed:?}; core calls unanswered {}; \
                 sent to Lichess {:?}",
                online.busy_challenge,
                cx.global::<crate::core::AppCore>().bridge.waiting(),
                writes(lichess),
            )
        },
    );
}

