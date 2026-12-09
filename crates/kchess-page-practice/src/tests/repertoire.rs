//! The Openings tab's repertoire trainer: with nothing to drill, a repertoire made from your
//! games; a study's line drilled by dragging its moves, a wrong move told what was expected, the
//! answer shown and the mistakes forgotten (and brought back); a named opening drilled and saved
//! as a study; and the repertoire checked against the databases and your games.

use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{
    ClearedMisses, DatabaseInfo, DatabaseSource, GameDbRepertoireBuilt, GameDbRepertoireCheck,
    GameDbRepertoireGames, GameDbRepertoireGap, GameDbRepertoireMove, GameDbStatus, GameDbVerdict,
    Keyed, Library, ProfileArea, StudyCommandResult,
};
use kchess_ui_board::testing::{Opened, RecordingBoard};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

use super::{Practice, open, open_with};
use crate::Tab;
use crate::repertoire::RepertoireAction;

/// Long enough for the other side's reply, or the next line, to come.
const REPLY: Duration = Duration::from_secs(2);

/// A study of one chapter: the Italian's first moves, a comment on Nf3.
fn italian() -> Library {
    serde_json::from_value(json!({
        "studies": [{
            "id": "s1", "name": "Italian", "pgn": "", "updatedAt": 1,
            "chapters": [
                { "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3 {Develops} Nc6 3. Bc4" },
                { "id": "c2", "name": "Other", "pgn": "1. d4 d5" },
            ],
        }],
        "games": [], "mistakes": [], "sessions": {}, "joinedTournaments": [],
        "repertoireMisses": {}, "repertoireSchedule": {},
    }))
    .expect("a library")
}

fn database(id: &str, source: DatabaseSource, player: Option<&str>) -> DatabaseInfo {
    serde_json::from_value(json!({
        "id": id, "name": format!("{id} games"), "source": source, "games": 10, "bytes": 1024,
        "updatedAt": 0, "indexDepth": 0,
        "player": player.map(|username| json!({ "site": "lichess", "username": username })),
    }))
    .expect("a database")
}

/// The core lists `databases` now, as after a change elsewhere.
fn list(page: &mut Practice, databases: Vec<DatabaseInfo>) {
    page.script.answer::<calls::GameDbStatus>(GameDbStatus {
        databases,
        busy: false,
    });
    let script = page.script.clone();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
}

/// The trainer's answers: the misses and schedule (none), and what moves and lines record.
fn repertoire_core(script: &kchess_ui_app::scripted::Script) {
    script
        .answer::<calls::PracticeLibrary>(Library::default())
        .on::<calls::RecordRepertoireMiss>(|call| {
            let fen = (call.fen.0, serde_json::Number::from(1));
            Ok(Keyed(vec![(call.key.0, Keyed(vec![fen]))]))
        })
        .answer::<calls::ReviewRepertoireLine>(Default::default())
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: Vec::new(),
            busy: false,
        });
}

impl Practice {
    /// The trainer's banner: its title and detail.
    fn feedback(&mut self) -> Option<(String, String)> {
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

    fn feedback_title(&mut self) -> String {
        self.feedback().expect("feedback").0
    }

    fn actions(&mut self) -> Vec<crate::Action> {
        self.read_with(|page, cx| page.actions(cx))
    }
}

/// The Italian's line, due for review since long ago.
fn due_italian() -> Library {
    let mut library = italian();
    let chapter = library.studies[0].chapters[0].clone();
    let roots = kchess_domain::training::repertoire_lines::study_roots(&[chapter]);
    let leaves = kchess_domain::training::repertoire_lines::leaves(&roots[0]);
    let line = kchess_domain::training::repertoire_lines::line_id(&roots[0], &leaves[0]);
    let card = json!({ "interval": 1, "ease": 2.5, "due": 0, "reps": 1, "lapses": 0 });
    library.repertoire_schedule =
        serde_json::from_value(json!({ "s1:white": { line: card } })).expect("a schedule");
    library
}

fn played(
    uci: &str,
    san: &str,
    games: u64,
    verdict: Option<GameDbVerdict>,
) -> GameDbRepertoireMove {
    GameDbRepertoireMove {
        uci: uci.into(),
        san: san.into(),
        games,
        white: games / 2,
        draws: games / 4,
        black: games / 4,
        rating: None,
        verdict,
    }
}

