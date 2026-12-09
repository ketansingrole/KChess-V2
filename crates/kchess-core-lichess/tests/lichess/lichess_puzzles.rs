//! Lichess puzzle endpoints over local
//! fixtures: reporting a solved puzzle, the next puzzle, the failed puzzles to replay, a puzzle
//! race's results, and the reconnect and unreadable-answer rules. These cover the endpoint contract.

use crate::fixtures;

use std::sync::Arc;

use serde_json::{Value, json};

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, lichess_service, serve};
use kchess_contracts::types::{PuzzleDifficulty, PuzzleGlicko, PuzzleRequest, PuzzleSolveRequest};
use kchess_core_lichess::lichess::accounts::Reply as Outcome;
use kchess_core_lichess::lichess::puzzles::{
    puzzle_next, puzzle_race, puzzle_replay, puzzle_solve,
};
use kchess_domain::color::Color;

fn service(base: &str) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

#[tokio::test]
async fn reports_a_solved_puzzle_as_json_and_returns_the_rating_change() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            "{\"rounds\":[{\"id\":\"p1\",\"ratingDiff\":12}]}".into(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
    let request = PuzzleSolveRequest {
        account: "Alice".into(),
        angle: "mateIn2".into(),
        id: "p1".into(),
        win: true,
        rated: true,
    };
    let Outcome::Done(result) = puzzle_solve(&lichess, &request).await.unwrap() else {
        panic!("the login is connected");
    };
    assert_eq!(result.rating_diff, Some(Some(12)));
    let sent = &fixture.requests()[0];
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.path(), "/api/puzzle/batch/mateIn2");
    assert_eq!(sent.header("authorization"), Some("Bearer lip_alice"));
    let body: serde_json::Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({ "solutions": [{ "id": "p1", "win": true, "rated": true }] })
    );
}

/// A puzzle as an entry of a Lichess batch.
fn batch_entry(id: &str) -> Value {
    json!({
        "game": {},
        "puzzle": { "id": id, "rating": 1500, "solution": ["f2f4"], "themes": [], "initialPly": 0 }
    })
}

