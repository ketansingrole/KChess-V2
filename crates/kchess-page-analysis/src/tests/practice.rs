//! Practising with the computer from the position shown: your moves rated, the computer's
//! replies added to the tree, a hint, a takeback, stepping away and back, and stopping.

use kchess_contracts::calls;
use kchess_contracts::types::BestLine;
use kchess_domain::training::guess::Eval;

use super::{Board, open_board};

/// The engine's move after `moves` in the Ruy Lopez, as far as these tests play it.
fn ruy_lopez(moves: &[String]) -> String {
    ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5a4"]
        .get(moves.len())
        .copied()
        .unwrap_or("e1g1")
        .to_string()
}

/// The board at the end of 1. e4 e5, over an engine that plays the Ruy Lopez.
fn after_e5(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open_board(cx, Default::default(), |script| {
        script.on::<calls::BestLine>(|call| {
            Ok(BestLine {
                uci: ruy_lopez(&call.moves.0),
                score: Some(Eval::Cp(30)),
            })
        });
    });
    board.load("1. e4 e5 *");
    board.click("analysis-end");
    board
}

fn status(board: &mut Board) -> Option<String> {
    board.label("practice-status")
}

