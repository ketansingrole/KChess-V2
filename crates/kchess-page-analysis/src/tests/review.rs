//! The game review: asked for, found already stored, stopped; its table's counts and its chart
//! taking the board to a move; and practising the game's mistakes on the board, found, missed,
//! hinted, revealed and finished.

use kchess_contracts::calls;
use kchess_contracts::types::{Drill, MistakesAdded};

use super::{Board, open_board, review_of};
use crate::game::STANDARD_FEN;

/// `GAME`'s main line, as `review_of` reviews it.
const PLAYED: &str = "1. e4 e5 2. Nf3 Nc6 *";

fn key() -> String {
    kchess_domain::records::review::review_key(
        STANDARD_FEN,
        &["e2e4", "e7e5", "g1f3", "b8c6"],
        None,
    )
}

/// The board with `PLAYED` on it, whose review the core keeps, the Review tool shown.
fn reviewed(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::ReviewGet>(Some(review_of(key())));
    });
    board.load(PLAYED);
    show_review(&mut board);
    board
}

fn show_review(board: &mut Board) {
    board.in_window(|_, cx| {
        crate::prefs::set(
            cx,
            kchess_ui_nav::page::ViewPreference::AnalysisTool(Some("review".into())),
        )
    });
}

/// White's blunder, 2. Nf3, kept to practise: Bc4 was the move.
fn blunder() -> Drill {
    Drill {
        id: format!("{}:2", key()),
        fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into(),
        solution: vec!["f1c4".into()],
        judgment: "blunder".into(),
        due_at: 0.into(),
        streak: 0.into(),
        attempts: 0.into(),
        variant: None,
        tactic: None,
    }
}

