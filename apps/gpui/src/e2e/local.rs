//! Over the board: two players at one board, and the chess clock.

use super::Harness;

fn board(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Over the board");
    app.find("chess-board");
    wait_resumed(&mut app);
    app
}

/// Until the saved game is read: the board takes no move before.
pub(super) fn wait_resumed(app: &mut Harness) {
    app.wait_for("the saved game to be read", |_, cx| {
        crate::shell::view::<crate::pages::local::LocalPage>(cx)
            .is_some_and(|page| page.read(cx).resumed())
    });
}

/// Type each move into the move box, as the players take turns at it.
pub(super) fn type_moves(app: &mut Harness, moves: &[&str]) {
    for (played, text) in moves.iter().enumerate() {
        app.click_label("Enter a chess move in SAN or UCI");
        app.type_text(text);
        app.press("enter");
        app.wait_for_moves(&moves[..=played]);
    }
}

const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

#[gpui_kit::test]
fn a_game_in_progress_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "c5", "Nf3"]);
    let mut app = app.restart();
    app.open("Over the board");
    app.wait_for_moves(&["e4", "c5", "Nf3"]);
    assert_eq!(app.side_to_move(), "Black");
}

/// Wait for the save dialog and answer it with `name` in `folder`; the path chosen.
fn save_as(app: &mut Harness, folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    app.wait_for_save_dialog();
    let path = folder.join(name);
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    path
}

