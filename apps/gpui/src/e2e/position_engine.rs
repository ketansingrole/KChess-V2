//! The position engine (`kchess_ui_board::position_engine`) over the app's scripted engine.

use kchess_contracts::types::AnalysisRequest;

use super::Harness;
use kchess_ui_board::position_engine::PositionEngine;

fn search(fen: &str) -> AnalysisRequest {
    AnalysisRequest {
        fen: fen.to_string(),
        lines: 1,
        infinite: Some(true),
        root_fen: None,
        moves: Some(Vec::new()),
        client_id: None,
        variant: None,
        lichess_engine: None,
    }
}

