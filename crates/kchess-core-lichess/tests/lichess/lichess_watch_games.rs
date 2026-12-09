//! Watch's lists of live games over local fixtures: a player's current game, a game's spectator
//! chat, a TV channel's other games, the live streamers, the current simuls, and the games streams (the players'
//! games against each other, and boards side by side with games added to them).

use crate::fixtures;
use crate::support::until;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, Request, lichess_service, serve};
use kchess_contracts::types::{ChatRoom, GamesUpdate};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::watch::{
    GameStreams, current_game, current_simuls, game_chat, live_streamers, tv_channel_games,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

fn service(base: &str, host: &Arc<Recording>) -> Arc<Lichess> {
    lichess_service(
        base,
        host,
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
    )
}

/// The `watch:games` updates the host was sent, in order.
fn updates(host: &Recording) -> Vec<GamesUpdate> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "watch:games")
        .map(|(_, payload)| serde_json::from_value(payload.clone()).unwrap())
        .collect()
}

fn line(value: Value) -> String {
    format!("{value}\n")
}

#[tokio::test]
async fn a_tv_channels_games_show_where_their_moves_have_reached() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/tv/rapid" => Reply::Text(
            200,
            "application/x-ndjson",
            [
                json!({
                    "id": "uMfNoaRi", "variant": "standard", "speed": "rapid",
                    "status": "started", "moves": "e4 c5",
                    "players": {
                        "white": { "user": { "name": "Heisenberg01", "title": "FM" }, "rating": 3205 },
                        "black": { "user": { "name": "Bandonio" }, "rating": 2938 },
                    },
                }),
                json!({ "id": "noMoves1", "status": "started" }),
            ]
            .map(line)
            .concat(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let games = tv_channel_games(&service(&fixture.base, &host), "rapid")
        .await
        .unwrap();
    let asked = &fixture.to("/api/tv/rapid")[0];
    assert_eq!(asked.method, "GET");
    assert_eq!(
        asked.query_string(),
        "nb=10&moves=true&tags=false&clocks=false&opening=false"
    );
    assert_eq!(asked.header("accept"), Some("application/x-ndjson"));
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].id, "uMfNoaRi");
    assert_eq!(games[0].white.name, "Heisenberg01");
    assert_eq!(games[0].white.title.as_deref(), Some("FM"));
    assert_eq!(games[0].black.rating, Some(2938.0));
    assert_eq!(
        games[0].fen.as_deref(),
        Some("rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1")
    );
    assert_eq!(games[0].last_move.as_deref(), Some("c7c5"));
    assert!(!games[0].finished);
    // A game without moves is at its start.
    assert_eq!(
        games[1].fen.as_deref(),
        Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
    );
}

/// A games-stream record of `id`, between `white` and `black`, as Lichess sends it.
fn streamed(id: &str, white: &str, black: &str, status: &str, winner: Option<&str>) -> String {
    let mut game = json!({
        "id": id, "rated": false, "variant": "standard", "speed": "blitz",
        "status": if status == "started" { 20 } else { 30 },
        "statusName": status,
        "players": { "white": { "userId": white, "rating": 1500 },
                     "black": { "userId": black, "rating": 1600 } },
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    line(game)
}

/// A game's export line at its start plus `moves`.
fn exported(id: &str, moves: &str, status: &str) -> String {
    line(json!({
        "id": id, "variant": "standard", "speed": "blitz", "status": status, "moves": moves,
        "players": { "white": { "user": { "name": "Alice" }, "rating": 1500 },
                     "black": { "user": { "name": "Bob" }, "rating": 1600 } },
    }))
}

