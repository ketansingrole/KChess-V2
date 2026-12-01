//! An arena's, a Swiss event's or a broadcast's games downloaded into a database, through the
//! core's methods, against a local stand-in for Lichess's game exports.

use std::path::Path;
use std::sync::Arc;

use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};

use crate::fixtures::{self, Reply};
use crate::support;

fn game(white: &str, black: &str, moves: &str) -> String {
    format!(
        "[Event \"Club Arena\"]\n[Site \"https://lichess.org/x\"]\n[Date \"2026.11.01\"]\n\
         [White \"{white}\"]\n[Black \"{black}\"]\n[Result \"1-0\"]\n\n{moves} 1-0\n\n\n"
    )
}

fn open(profile: &Path, base: &str) -> Arc<Core> {
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(base.to_string()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.to_path_buf())
    };
    Arc::new(Core::open(config, support::host()).expect("opens"))
}

/// What the databases folder holds besides the databases themselves.
fn leftovers(profile: &Path) -> Vec<String> {
    std::fs::read_dir(profile.join("databases"))
        .map(|entries| {
            entries
                .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    !name.ends_with(".kdb") && !name.ends_with("-wal") && !name.ends_with("-shm")
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn databases(core: &Core) -> Vec<Value> {
    let status = core.call("gameDbStatus", vec![]).await.expect("status");
    status["databases"].as_array().expect("databases").clone()
}

#[tokio::test]
async fn an_events_games_make_a_new_database_or_join_one_already_here() {
    let profile = tempfile::tempdir().expect("profile");
    let fixture = fixtures::serve(|request| match request.path() {
        "/api/tournament/Club1234/games" => Reply::Text(
            200,
            "application/x-chess-pgn",
            [
                game("Bob", "Carol", "1. e4 e5 2. Nf3"),
                game("Carol", "Dave", "1. d4 d5"),
            ]
            .concat(),
        ),
        "/api/swiss/Swiss123/games" => Reply::Text(
            200,
            "application/x-chess-pgn",
            game("Erin", "Bob", "1. c4 e5"),
        ),
        "/api/tournament/Empty123/games" => {
            Reply::Text(200, "application/x-chess-pgn", String::new())
        }
        _ => Reply::Json(404, json!({ "error": "Not found" }).to_string()),
    })
    .await;
    let core = open(profile.path(), &fixture.base);
    let installed = core
        .call(
            "gameDbTournamentInstall",
            vec![
                json!("arena"),
                json!("Club1234"),
                Value::Null,
                json!("Club Arena"),
            ],
        )
        .await
        .expect("downloads");
    assert_eq!(installed["added"], 2);
    let id = installed["database"]["id"]
        .as_str()
        .expect("an id")
        .to_string();
    assert_eq!(installed["database"]["name"], "Club Arena");
    assert_eq!(installed["database"]["games"], 2);
    let asked = &fixture.to("/api/tournament/Club1234/games")[0];
    assert_eq!(asked.header("accept"), Some("application/x-chess-pgn"));
    assert_eq!(asked.query("clocks").as_deref(), Some("true"));

    // A Swiss event's games join the database already here.
    let joined = core
        .call(
            "gameDbTournamentInstall",
            vec![json!("swiss"), json!("Swiss123"), json!(id), Value::Null],
        )
        .await
        .expect("downloads into it");
    assert_eq!(joined["added"], 1);
    assert_eq!(joined["database"]["id"], id.as_str());
    assert_eq!(joined["database"]["games"], 3);
    assert_eq!(databases(&core).await.len(), 1);

    // An event without games leaves nothing behind.
    let empty = core
        .call(
            "gameDbTournamentInstall",
            vec![
                json!("arena"),
                json!("Empty123"),
                Value::Null,
                json!("Nothing"),
            ],
        )
        .await
        .expect_err("refused");
    assert_eq!(empty.message, "This tournament has no games yet.");
    let neither = core
        .call(
            "gameDbTournamentInstall",
            vec![json!("arena"), json!("Club1234"), Value::Null, Value::Null],
        )
        .await
        .expect_err("refused");
    assert_eq!(neither.message, "Choose a database, or name a new one.");
    assert_eq!(databases(&core).await.len(), 1);
    assert!(leftovers(profile.path()).is_empty());
    core.close().await;
}

/// A broadcast round's games make a new database, and the whole event's join it: each is asked
/// for as PGN with its clocks and comments.
#[tokio::test]
async fn a_broadcasts_games_make_a_new_database_or_join_one_already_here() {
    let profile = tempfile::tempdir().expect("profile");
    let fixture = fixtures::serve(|request| match request.path() {
        "/api/broadcast/round/Round123.pgn" => Reply::Text(
            200,
            "application/x-chess-pgn",
            game("Bob", "Carol", "1. e4 e5 2. Nf3"),
        ),
        "/api/broadcast/Tour1234.pgn" => Reply::Text(
            200,
            "application/x-chess-pgn",
            [
                game("Carol", "Dave", "1. d4 d5"),
                game("Erin", "Bob", "1. c4 e5"),
            ]
            .concat(),
        ),
        _ => Reply::Json(404, json!({ "error": "Not found" }).to_string()),
    })
    .await;
    let core = open(profile.path(), &fixture.base);
    let installed = core
        .call(
            "gameDbBroadcastInstall",
            vec![
                json!("round"),
                json!("Round123"),
                Value::Null,
                json!("Final round"),
            ],
        )
        .await
        .expect("downloads");
    assert_eq!(installed["added"], 1);
    assert_eq!(installed["database"]["name"], "Final round");
    let id = installed["database"]["id"]
        .as_str()
        .expect("an id")
        .to_string();
    let asked = &fixture.to("/api/broadcast/round/Round123.pgn")[0];
    assert_eq!(asked.header("accept"), Some("application/x-chess-pgn"));
    assert_eq!(asked.query("clocks").as_deref(), Some("true"));
    assert_eq!(asked.query("comments").as_deref(), Some("true"));

    let joined = core
        .call(
            "gameDbBroadcastInstall",
            vec![json!("tour"), json!("Tour1234"), json!(id), Value::Null],
        )
        .await
        .expect("downloads into it");
    assert_eq!(joined["added"], 2);
    assert_eq!(joined["database"]["id"], id.as_str());
    assert_eq!(joined["database"]["games"], 3);
    assert_eq!(databases(&core).await.len(), 1);
    assert!(leftovers(profile.path()).is_empty());
}
