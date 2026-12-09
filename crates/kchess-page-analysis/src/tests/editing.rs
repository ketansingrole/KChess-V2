//! Moving through a game and editing it as a person does: the step buttons and keys, a move
//! clicked in the list, moves played on the board, the More menu's edits and their Undo, and
//! a move's comment and annotation written under the list.

use crate::game::tree::path_of;

use super::{Board, GAME, open};

/// The path of the line `moves`, in UCI.
fn path(moves: &[&str]) -> String {
    let moves: Vec<String> = moves.iter().map(|uci| (*uci).to_string()).collect();
    path_of(&moves)
}

/// Copy FEN, Copy PGN and Copy line put the position, the game and the line shown on the
/// clipboard.
#[gpui_kit::test]
fn the_copies_reach_the_clipboard(cx: &mut gpui_kit::TestAppContext) {
    let mut board: Board = open(cx);
    board.load(GAME);
    board.click("analysis-forward");
    let clipboard = |board: &mut Board| {
        board.read_with(|_, cx| {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default()
        })
    };
    board.more("Copy FEN");
    assert_eq!(clipboard(&mut board), super::AFTER_E4);
    board.more("Copy PGN");
    assert!(clipboard(&mut board).contains("Develops"));
    board.click("analysis-end");
    board.more("Copy line");
    let line = clipboard(&mut board);
    assert!(line.contains("Nc6") && !line.contains("c5"), "{line}");
}

