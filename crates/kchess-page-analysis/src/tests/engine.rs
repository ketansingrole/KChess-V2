//! The engine panel: the search the board asks for, its lines shown and played, the engine
//! turned off and on, Stockfish missing, a failed search, the threat and Lichess's cloud
//! evaluation.

use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisReason, AnalysisUpdate, CloudEval, CloudLine, EngineLine};

use super::{Board, open, open_board, stockfish};

/// A line scored `cp` for White.
fn line(rank: u32, cp: f64, pv: &[&str]) -> EngineLine {
    EngineLine {
        rank,
        depth: 20.,
        cp: Some(cp),
        mate: None,
        pv: pv.iter().map(|uci| (*uci).to_string()).collect(),
    }
}

/// The engine answers the board's search with `lines`, `done` or still searching.
fn answer(board: &mut Board, lines: Vec<EngineLine>, done: bool, error: Option<&str>) {
    let (client, _) = board.read(|page| page.engine_search());
    let (fen, context) = board.read(|page| page.engine_target());
    let update = AnalysisUpdate {
        id: 100,
        fen,
        depth: 20.,
        nps: None,
        lines,
        done,
        context,
        client_id: client.map(|client| client as i64),
        reason: done.then_some(AnalysisReason::Completed),
        engine: "stockfish".into(),
        error: error.map(str::to_string),
    };
    board.core_event(CoreEvent::Analysis(update));
}

/// The engine's settings shown, opened unless they are.
fn settings(board: &mut Board) {
    if !board.shows("infinite") {
        board.click("engine-settings-button");
    }
}

