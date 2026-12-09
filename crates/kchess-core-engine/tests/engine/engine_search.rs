//! `bestMove` and `humanMove` through the scripted engine: level options, the random-move path,
//! the lines a human move draws from, invalid input, superseded
//! searches reaching the engine, the warm process, and the computer-playing bookkeeping.

use crate::support;

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kchess_core_engine::engine::search::{RandomSource, SUPERSEDED, Search};
use serde_json::json;
use support::{context, fake_path, host, log_path, received, scheduler, wait_until};

fn search_with(mode: &str, battery: bool, log: &Path) -> (Search, Arc<support::Recording>) {
    let host = host();
    let ctx = context(&host, scheduler(4, battery), mode, log);
    (Search::new(ctx), host)
}

#[tokio::test]
async fn best_move_sends_the_level_options_and_the_position() {
    let log = log_path("best-move");
    let (search, _) = search_with("search", false, &log);
    // Beginner plays random moves some of the time, so its move is not the engine's.
    for level in ["casual", "max"] {
        let mv = search
            .best_move(
                json!(["e2e4"]),
                level,
                &fake_path(),
                json!({ "movetime": 100 }),
            )
            .await
            .expect("a move");
        // The scripted engine answers with the first move of its principal variation.
        assert_eq!(mv, "e2e4", "{level}");
    }
    let lines = received(&log);
    assert!(
        lines
            .iter()
            .any(|line| line == "position startpos moves e2e4")
    );
    assert!(lines.iter().any(|line| line == "go movetime 100"));
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name Threads value 4")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name Hash value 64")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name UCI_Chess960 value false")
    );
    // Casual is rated (UCI_Elo), so strength is limited; full-strength levels are not.
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name UCI_LimitStrength value true")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name UCI_Elo value 1350")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name Skill Level value 20")
    );
}

#[tokio::test]
async fn invalid_moves_are_refused_before_any_engine_starts() {
    let log = log_path("invalid");
    let (search, _) = search_with("search", false, &log);
    let error = search
        .best_move(json!(["e2e5"]), "max", &fake_path(), json!({}))
        .await
        .expect_err("an illegal move");
    assert_eq!(error.message, "Invalid computer position or move history.");
    assert!(received(&log).is_empty(), "no engine was started");
}

#[tokio::test]
async fn trusted_engine_paths_are_forgotten_on_reset() {
    let log = log_path("trust");
    let (search, _) = search_with("search", false, &log);
    let path = Path::new("/opt/engines/stockfish");
    assert!(!search.is_trusted_engine_path(path));
    search.trust_engine_path(path);
    assert!(search.is_trusted_engine_path(path));
    search.reset_engine();
    assert!(!search.is_trusted_engine_path(path));
}

/// `human_move` with the scripted `human` engine, whose five lines are two good moves, a fair
/// one, a pawn's mistake and one that lets the opponent mate, and a random source fixed at `roll`.
fn human_search(roll: f64, log: &Path) -> Search {
    let host = host();
    let ctx = context(&host, scheduler(4, false), "human", log);
    let random: RandomSource = Arc::new(move || roll);
    Search::with_random(ctx, random)
}

