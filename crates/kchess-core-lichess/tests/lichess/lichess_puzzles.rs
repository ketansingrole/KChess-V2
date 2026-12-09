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
async fn cancels_a_puzzle_result_after_headers_while_its_body_is_stalled() {
    use std::time::Duration;
    use tokio::sync::mpsc;
    for status in [200, 500] {
        let (send, receive) = mpsc::unbounded_channel();
        let mut receive = Some(receive);
        let fixture =
            serve(move |_| Reply::StreamText(status, "application/json", receive.take().unwrap()))
                .await;
        let host = Arc::new(Recording::default());
        let lichess = lichess_service(
            &fixture.base,
            &host,
            MemoryStore::with_accounts(&[("Alice", true)]),
            MemoryTokens::with(&[("Alice", "lip_alice")]),
        );
        let solving = tokio::spawn({
            let lichess = Arc::clone(&lichess);
            async move {
                puzzle_solve(
                    &lichess,
                    &PuzzleSolveRequest {
                        account: "Alice".into(),
                        angle: "fork".into(),
                        id: "p1".into(),
                        win: true,
                        rated: true,
                    },
                )
                .await
            }
        });
        send.send("{\"rounds\":".into()).unwrap();
        // Policy records a request only after accepting its response headers.
        tokio::time::timeout(Duration::from_secs(5), async {
            while host.usage_events().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("response headers accepted");
        assert!(!solving.is_finished());
        lichess.lifetime().cancel();
        let error = tokio::time::timeout(Duration::from_secs(1), solving)
            .await
            .expect("body cancellation is prompt")
            .expect("task")
            .expect_err("cancelled result");
        assert!(error.aborted);
        assert_eq!(
            fixture.requests().len(),
            1,
            "ambiguous result is never retried"
        );
        drop(send);
    }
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

#[tokio::test]
async fn an_unrated_result_reports_no_rating_change() {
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
        angle: "fork".into(),
        id: "p1".into(),
        win: false,
        rated: false,
    };
    let Outcome::Done(result) = puzzle_solve(&lichess, &request).await.unwrap() else {
        panic!("the login is connected");
    };
    assert_eq!(result.rating_diff, None);
}

#[tokio::test]
async fn a_refused_login_asks_the_user_to_connect_again() {
    let fixture = serve(|_| Reply::Json(401, "{}".into())).await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: "Alice".into(),
        angle: "mix".into(),
        difficulty: PuzzleDifficulty::Normal,
        color: None,
    };
    assert_eq!(
        puzzle_next(&lichess, &request).await.unwrap(),
        Outcome::NeedsReconnect
    );
}

#[tokio::test]
async fn a_theme_with_no_puzzles_left_is_an_empty_draw_not_a_failure() {
    // A narrow opening theme at Harder: Lichess answers an empty batch once the account has
    // played the puzzles near its rating. KChess showed that as "Could not get a puzzle".
    let fixture = serve(|_| {
        Reply::Json(
            200,
            "{\"puzzles\":[],\"glicko\":{\"rating\":1620.5}}".into(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: "Alice".into(),
        angle: "Anderssens_Opening_Polish_Gambit".into(),
        difficulty: PuzzleDifficulty::Harder,
        color: Some(Color::White),
    };
    let Outcome::Done(draw) = puzzle_next(&lichess, &request).await.unwrap() else {
        panic!("the login is connected");
    };
    assert_eq!(draw.puzzle, None);
    assert_eq!(
        draw.glicko,
        Some(PuzzleGlicko {
            rating: Some(1620.5),
            deviation: None,
            provisional: None
        })
    );
    assert_eq!(
        serde_json::to_value(&draw).unwrap(),
        json!({ "glicko": { "rating": 1620.5 } })
    );
    let sent = &fixture.requests()[0];
    assert_eq!(sent.query("nb").as_deref(), Some("10"));
    assert_eq!(sent.query("difficulty").as_deref(), Some("harder"));
    assert_eq!(sent.query("color").as_deref(), Some("white"));

    // Without an account, Lichess answers 404 when it has no puzzle to give.
    let fixture = serve(|_| Reply::Json(404, "{\"error\":\"Not found\"}".into())).await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: String::new(),
        ..request
    };
    let Outcome::Done(draw) = puzzle_next(&lichess, &request).await.unwrap() else {
        panic!("anonymous draws need no login");
    };
    assert_eq!(draw.puzzle, None);
}

/// Only Lichess having no puzzle is an empty draw: any other failure is an error.
#[tokio::test]
async fn an_anonymous_draw_that_fails_is_an_error_not_an_empty_draw() {
    let fixture = serve(|_| Reply::Json(500, "{}".into())).await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: String::new(),
        angle: "mix".into(),
        difficulty: PuzzleDifficulty::Normal,
        color: None,
    };
    let error = puzzle_next(&lichess, &request).await.unwrap_err();
    assert_eq!(error.kind, Some(kchess_contracts::ErrorKind::Unavailable));
}

#[tokio::test]
async fn an_answer_that_is_not_a_puzzle_is_refused() {
    let fixture = serve(|_| Reply::Json(200, "{}".into())).await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: String::new(),
        angle: "mix".into(),
        difficulty: PuzzleDifficulty::Normal,
        color: None,
    };
    let error = puzzle_next(&lichess, &request).await.unwrap_err();
    assert!(error.message.contains("could not read"));
    // Anonymous training sends no login.
    assert!(fixture.requests()[0].header("authorization").is_none());
}

#[tokio::test]
async fn requests_name_the_app() {
    // Lichess answers a request without a User-Agent with a 403 page: Practice puzzles failed with
    // "Lichess 403 from GET /api/puzzle/next: unexpected page response".
    let fixture = serve(|_| Reply::Json(404, "{\"error\":\"Not found\"}".into())).await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: String::new(),
        angle: "mix".into(),
        difficulty: PuzzleDifficulty::Normal,
        color: None,
    };
    puzzle_next(&lichess, &request).await.unwrap();
    assert_eq!(
        fixture.requests()[0].header("user-agent"),
        Some(kchess_contracts::USER_AGENT)
    );
}

/// A puzzle as an entry of a Lichess batch.
fn batch_entry(id: &str) -> Value {
    json!({
        "game": {},
        "puzzle": { "id": id, "rating": 1500, "solution": ["f2f4"], "themes": [], "initialPly": 0 }
    })
}

#[tokio::test]
async fn next_moves_on_while_lichess_still_serves_the_puzzle_just_shown() {
    // Lichess serves its next unplayed puzzles until a result reaches it: Next on a puzzle left
    // unfinished (or before its result arrived) drew the same puzzle again, so Next looked dead.
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({ "puzzles": [batch_entry("AAAAA"), batch_entry("BBBBB"), batch_entry("CCCCC")] })
                .to_string(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequest {
        account: "Alice".into(),
        angle: "pawnEndgame".into(),
        difficulty: PuzzleDifficulty::Harder,
        color: None,
    };
    let mut drawn = Vec::new();
    for _ in 0..4 {
        let Outcome::Done(draw) = puzzle_next(&lichess, &request).await.unwrap() else {
            panic!("a puzzle");
        };
        drawn.push(draw.puzzle.expect("a puzzle").id);
    }
    // Each Next shows another puzzle; once all were shown, the one shown longest ago returns.
    assert_eq!(drawn, ["AAAAA", "BBBBB", "CCCCC", "AAAAA"]);
}

/// The failed puzzles of a theme, as Lichess's example answers them: asked as the account, for
/// the period and theme chosen, in Lichess's order.
#[tokio::test]
async fn replay_reads_the_failed_puzzles_of_a_theme_as_the_account() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "replay": { "days": 90, "theme": "fork", "nb": 3, "remaining": ["8cQU4", "DqEoW", "7Ex6n"] },
                "angle": { "key": "fork", "name": "Fork", "desc": "A move that attacks two pieces." },
            })
            .to_string(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
    let Outcome::Done(replay) = puzzle_replay(&lichess, "Alice", 90, "fork").await.unwrap() else {
        panic!("the login is connected");
    };
    assert_eq!(replay.remaining, ["8cQU4", "DqEoW", "7Ex6n"]);
    assert_eq!(replay.name, "Fork");
    assert_eq!((replay.days, replay.theme.as_str()), (90, "fork"));
    let sent = &fixture.requests()[0];
    assert_eq!(
        (sent.method.as_str(), sent.target.as_str()),
        ("GET", "/api/puzzle/replay/90/fork")
    );
    assert_eq!(sent.header("authorization"), Some("Bearer lip_alice"));
}

/// No puzzles left to replay: Lichess answers 404, which is an empty list, not a failure.
#[tokio::test]
async fn replay_with_nothing_left_is_an_empty_list() {
    let fixture =
        serve(|_| Reply::Json(404, json!({ "error": "No puzzles to replay" }).to_string())).await;
    let lichess = service(&fixture.base);
    let Outcome::Done(replay) = puzzle_replay(&lichess, "Alice", 30, "mix").await.unwrap() else {
        panic!("the login is connected");
    };
    assert!(replay.remaining.is_empty());
    // Another failure is one.
    let fixture = serve(|_| Reply::Json(500, "{}".into())).await;
    let lichess = service(&fixture.base);
    assert!(puzzle_replay(&lichess, "Alice", 30, "mix").await.is_err());
    // A login Lichess refuses asks to reconnect; an account without one sends nothing.
    let fixture = serve(|_| Reply::Json(401, "{}".into())).await;
    let lichess = service(&fixture.base);
    assert_eq!(
        puzzle_replay(&lichess, "Alice", 30, "mix").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(
        puzzle_replay(&lichess, "Carol", 30, "mix").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(fixture.requests().len(), 1);
}

/// A race's results as Lichess's example answers them: best score first, an anonymous racer
/// told from a signed-in one, and the race's puzzles counted.
#[tokio::test]
async fn a_race_reads_its_players_best_first() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "id": "nkEw7",
                "owner": "lichess",
                "players": [
                    { "name": "Dswift1_Makar-1", "id": "dswift1_makar-1", "score": 41 },
                    { "name": "Hossienshirmohamady", "id": "hossienshirmohamady", "score": 62 },
                    { "name": "BubblyBakerHound", "score": 6 },
                ],
                "puzzles": [
                    { "id": "oiHY2", "fen": "8/8/8/8/8/8/8/8 b - - 1 38", "line": "d5d4", "rating": 1016 },
                    { "id": "3EzyJ", "fen": "8/8/8/8/8/8/8/8 b - - 5 38", "line": "e7e3", "rating": 1031 },
                ],
                "startsAt": 1758635599928_i64,
                "finishesAt": 1758635689928_i64,
            })
            .to_string(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
    let race = puzzle_race(&lichess, "nkEw7").await.unwrap();
    let players: Vec<(&str, i64, bool)> = race
        .players
        .iter()
        .map(|player| (player.name.as_str(), player.score, player.user))
        .collect();
    assert_eq!(
        players,
        [
            ("Hossienshirmohamady", 62, true),
            ("Dswift1_Makar-1", 41, true),
            ("BubblyBakerHound", 6, false),
        ]
    );
    assert_eq!((race.owner.as_str(), race.puzzles), ("lichess", 2));
    assert_eq!(race.finishes_at - race.starts_at, 90_000);
    let sent = &fixture.requests()[0];
    assert_eq!(
        (sent.method.as_str(), sent.path()),
        ("GET", "/api/racer/nkEw7")
    );
}

/// Lichess forgets a race after half an hour: its 404 says so, not "not found".
#[tokio::test]
async fn a_race_lichess_no_longer_keeps_says_so() {
    let fixture = serve(|_| Reply::Json(404, json!({ "error": "Not found" }).to_string())).await;
    let lichess = service(&fixture.base);
    let error = puzzle_race(&lichess, "nkEw7").await.unwrap_err();
    assert_eq!(
        error.message,
        "Lichess no longer has this puzzle race: it keeps them for 30 minutes."
    );
}
