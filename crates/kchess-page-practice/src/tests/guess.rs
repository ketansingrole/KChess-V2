//! Guess the move: a game chosen (a PGN typed, a famous game, a Lichess player's game or one from
//! your databases), its moves guessed by dragging them, scored with and without the engine, and
//! the total once it is through.

use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{
    AnalysisRequest, AnalysisUpdate, DatabaseInfo, DatabaseSource, EngineLine, EngineManaged,
    EngineStatus, GameDbPage, GameDbRow, GameDbStatus, GameResult, LichessGame, ProfileArea,
};
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_app::scripted::Script;

use super::{Practice, open};
use crate::Tab;

/// A short game: White's moves are e4 and Nf3.
const GAME: &str =
    "[White \"Morphy\"]\n[Black \"Duke\"]\n[Date \"1858.??.??\"]\n\n1. e4 e5 2. Nf3 Nc6 *";

/// The other side's move follows a guess after this long (`guess::REPLY`).
const REPLY: Duration = Duration::from_millis(450);

fn engine_status(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}

/// Guess the move over a core whose engine is installed or not, with no game database.
fn guess(cx: &mut gpui_kit::TestAppContext, engine: bool) -> Practice {
    open(cx, Tab::Guess, |script: &Script| {
        script
            .answer::<calls::EngineStatus>(engine_status(engine))
            .answer::<calls::StartAnalysis>(1)
            .answer::<calls::StopAnalysis>(())
            .answer::<calls::GameDbStatus>(GameDbStatus {
                databases: Vec::new(),
                busy: false,
            })
            .answer::<calls::SearchPlayers>(Vec::new());
    })
}

impl Practice {
    /// Type `pgn` in the game field and start it.
    fn start_typed(&mut self, pgn: &str) {
        self.click_label("Game PGN");
        self.type_text(pgn);
        self.click("guess-start");
    }

    /// The banner over the moves: its title and its detail.
    fn banner(&mut self) -> Option<(String, String)> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window.try_find("status-banner").map(|banner| {
                (
                    banner.label().unwrap_or_default().to_string(),
                    banner.description().unwrap_or_default().to_string(),
                )
            })
        })
    }

    fn score(&mut self) -> String {
        self.label("guess-score").expect("the score")
    }

    /// Drag a move on the board, White at the bottom.
    fn play(&mut self, from: &str, to: &str) {
        self.drag_square(from, to, true);
    }

    /// The engine's search asked last.
    fn searched(&self) -> AnalysisRequest {
        let calls = self.script.calls::<calls::StartAnalysis>();
        let last = calls.last().expect("a search");
        serde_json::from_value(last[0].clone()).expect("a search request")
    }

    /// The engine reports `lines` (each its first move and White's centipawns) for the search
    /// asked last, deep enough to end the look.
    fn engine_says(&mut self, lines: &[(&str, f64)]) {
        let request = self.searched();
        let moves = request.moves.clone().unwrap_or_default();
        let root = request
            .root_fen
            .clone()
            .unwrap_or_else(|| request.fen.clone());
        let update = AnalysisUpdate {
            id: 1,
            fen: request.fen.clone(),
            depth: 20.,
            nps: None,
            lines: lines
                .iter()
                .enumerate()
                .map(|(rank, (first, cp))| EngineLine {
                    rank: rank as u32 + 1,
                    depth: 20.,
                    cp: Some(*cp),
                    mate: None,
                    pv: vec![(*first).to_string()],
                })
                .collect(),
            done: false,
            context: kchess_domain::records::context::analysis_context(&root, &moves),
            client_id: request.client_id.and_then(|id| i64::try_from(id).ok()),
            reason: None,
            engine: "stockfish".into(),
            error: None,
        };
        self.in_window(move |_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(ClientEvent::Event(CoreEvent::Analysis(update)))
            });
        });
    }
}

fn lichess_game(id: &str, color: &str) -> LichessGame {
    serde_json::from_value(serde_json::json!({
        "id": id, "account": "Alice", "createdAt": 0, "lastMoveAt": 0, "rated": true,
        "speed": "blitz", "perf": "blitz", "status": "mate", "color": color,
        "opponent": "bob", "moves": "e4 e5",
    }))
    .expect("a Lichess game")
}

fn database(id: &str, name: &str) -> DatabaseInfo {
    DatabaseInfo {
        id: id.into(),
        name: name.into(),
        source: DatabaseSource::Imported,
        games: 2,
        bytes: 2048,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

fn row(id: u64, white: &str, black: &str) -> GameDbRow {
    GameDbRow {
        id,
        white: white.into(),
        black: black.into(),
        white_elo: None,
        black_elo: None,
        result: GameResult::BlackWins,
        event: None,
        site: None,
        date: None,
        round: None,
        eco: None,
        opening: None,
        plies: 4,
    }
}

