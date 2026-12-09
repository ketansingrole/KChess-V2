//! Game history: finished games listed, opened and kept.

use gpui_kit::test::TestWindowExt as _;

use super::Harness;

const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

/// Play moves over the board by typing them, from wherever the app is.
fn play_over_the_board(app: &mut Harness, moves: &[&str]) {
    app.open("Over the board");
    super::local::wait_resumed(app);
    for (played, text) in moves.iter().enumerate() {
        app.click_label("Enter a chess move in SAN or UCI");
        app.type_text(text);
        app.press("enter");
        app.wait_for_moves(&moves[..=played]);
    }
}

/// Game history with the games played over the board listed.
fn board_games(app: &mut Harness) {
    app.open("Game history");
    app.click(("history-source", 1usize));
}

/// A finished game of Scholar's mate, then history over the board.
fn mate_in_history(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    play_over_the_board(&mut app, &SCHOLARS_MATE);
    board_games(&mut app);
    app
}

#[gpui_kit::test]
fn finished_games_are_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let app = mate_in_history(cx);
    let mut app = app.restart();
    board_games(&mut app);
    app.click(("history-row", 0usize));
    app.wait_for_moves(&SCHOLARS_MATE);
}

