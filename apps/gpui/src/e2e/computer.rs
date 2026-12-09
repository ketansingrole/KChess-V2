//! Play with computer in the whole app, against the scripted engine (it always answers `e2e4`, so
//! the computer moves only when it has White): the app's keys, Quick Pick, a restart, the game
//! databases and Lichess. The page on its own is tested in its crate
//! (`crates/kchess-page-computer/src/tests.rs`).

use super::{Harness, game_sounds, hear_sounds};

/// The page, once its game takes moves: the board shows at once, but moves wait for the engine to
/// be ready. Clicks before that were ignored, and Windows CI, where each test binary's engine
/// starts cold, failed `a_clicked_move_is_played` with no move played now and then.
fn computer(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Play with computer");
    app.find("chess-board");
    wait_playable(&mut app);
    app
}

/// Until the page takes moves: the saved game is restored and the engine is ready, which a new
/// game (another variant's engine) waits for again. The page itself is asked, not the move field
/// as last drawn, which can still show the game before.
pub(super) fn wait_playable(app: &mut Harness) {
    app.wait_for("the game to take moves", |_, cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx)
            .is_some_and(|page| page.read(cx).takes_moves())
    });
}

