//! A Chess.com player looked up on Players (`Chesscom::profile`) against a local fixture of its
//! public API: their profile and stats read into ratings, best ratings and record per speed,
//! nothing stored, and an unknown or unreachable player said so.

use std::sync::Arc;

use kchess_contracts::types::{ChesscomPlayer, ChesscomRating, ChesscomSpeed};
use kchess_core_base::host::Config;
use kchess_core_chesscom::chesscom::Chesscom;
use kchess_core_store::store::{Database, chesscom};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::fixtures::{Fixture, Reply, Request, serve};
use crate::support::Recording;

struct Lookup {
    _dir: tempfile::TempDir,
    database: Arc<Database>,
    chesscom: Chesscom,
}

fn lookup(fixture: &Fixture) -> Lookup {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Recording::default());
    let database = Arc::new(Database::new(
        Config::new(dir.path().to_path_buf()),
        host.clone(),
    ));
    let chesscom = Chesscom::new(
        Arc::clone(&database),
        host,
        Some(fixture.base.clone()),
        CancellationToken::new(),
    )
    .unwrap();
    Lookup {
        _dir: dir,
        database,
        chesscom,
    }
}

fn profile_body() -> String {
    json!({
        "username": "alice",
        "url": "https://www.chess.com/member/Alice",
        "title": "IM",
        "name": " Alice Example ",
        "joined": 1_300_000_000,
        "last_online": 1_700_000_000,
        "status": "premium",
    })
    .to_string()
}

/// Blitz and daily played, rapid with a record but no rating yet, a puzzle rating that is not a
/// speed.
fn stats_body() -> String {
    json!({
        "chess_blitz": {
            "last": { "rating": 2410, "date": 1_699_000_000, "rd": 45 },
            "best": { "rating": 2502, "date": 1_650_000_000, "game": "https://www.chess.com/game/live/1" },
            "record": { "win": 300, "loss": 200, "draw": 50 },
        },
        "chess_daily": {
            "last": { "rating": 1900, "date": 1_690_000_000, "rd": 120 },
            "record": { "win": 4, "loss": 1, "draw": 0, "time_per_move": 3000, "timeout_percent": 0 },
        },
        "chess_rapid": { "record": { "win": 1, "loss": 0, "draw": 0 } },
        "tactics": { "highest": { "rating": 2800, "date": 1_600_000_000 } },
        "fide": 2350,
    })
    .to_string()
}

#[tokio::test]
async fn a_player_is_read_with_each_speeds_rating_best_and_record() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/pub/player/alice" => Reply::Json(200, profile_body()),
        "/pub/player/alice/stats" => Reply::Json(200, stats_body()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let lookup = lookup(&fixture);
    let player = lookup.chesscom.profile("ALICE").await.expect("the player");
    assert_eq!(
        player,
        ChesscomPlayer {
            username: "Alice".into(),
            title: Some("IM".into()),
            name: Some("Alice Example".into()),
            joined_at: Some(1_300_000_000_000),
            seen_at: Some(1_700_000_000_000),
            ratings: vec![
                ChesscomRating {
                    speed: ChesscomSpeed::Blitz,
                    rating: 2410,
                    deviation: Some(45),
                    rated_at: Some(1_699_000_000_000),
                    best: Some(2502),
                    best_at: Some(1_650_000_000_000),
                    win: 300,
                    draw: 50,
                    loss: 200,
                },
                ChesscomRating {
                    speed: ChesscomSpeed::Daily,
                    rating: 1900,
                    deviation: Some(120),
                    rated_at: Some(1_690_000_000_000),
                    best: None,
                    best_at: None,
                    win: 4,
                    draw: 0,
                    loss: 1,
                },
            ],
        }
    );
    assert_eq!(player.ratings[0].games(), 550);
    // Only the lowercase name is asked for, and looking a player up adds nobody.
    let paths: Vec<String> = fixture
        .requests()
        .iter()
        .map(|request| request.path().to_string())
        .collect();
    assert_eq!(paths, ["/pub/player/alice", "/pub/player/alice/stats"]);
    let accounts = lookup
        .database
        .read_async(|c| chesscom::accounts(c.db))
        .await
        .unwrap();
    assert!(accounts.is_empty());
}

#[tokio::test]
async fn a_player_who_never_played_has_no_ratings() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/pub/player/newbie" => Reply::Json(
            200,
            json!({ "username": "newbie", "url": "https://www.chess.com/member/newbie" })
                .to_string(),
        ),
        "/pub/player/newbie/stats" => Reply::Json(200, json!({ "fide": 0 }).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let player = lookup(&fixture)
        .chesscom
        .profile("newbie")
        .await
        .expect("the player");
    assert_eq!(player.username, "newbie");
    assert!(player.ratings.is_empty() && player.title.is_none() && player.joined_at.is_none());
}

#[tokio::test]
async fn an_unknown_player_is_named_and_their_stats_not_asked_for() {
    let fixture = serve(|_: &Request| Reply::Json(404, "{\"code\":0}".into())).await;
    let error = lookup(&fixture)
        .chesscom
        .profile("nobody_here")
        .await
        .unwrap_err();
    assert_eq!(error.message, "No Chess.com player is called nobody_here.");
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn stats_chesscom_cannot_send_fail_the_lookup() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/pub/player/alice" => Reply::Json(200, profile_body()),
        _ => Reply::Json(503, "{}".into()),
    })
    .await;
    let error = lookup(&fixture)
        .chesscom
        .profile("alice")
        .await
        .unwrap_err();
    assert_eq!(
        error.message,
        "Chess.com could not be reached. Try again later."
    );
}
