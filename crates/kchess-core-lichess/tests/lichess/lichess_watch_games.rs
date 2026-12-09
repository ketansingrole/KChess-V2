//! Watch's lists of live games over local fixtures: a player's current game, a game's spectator
//! chat, a TV channel's other games, the live streamers, the current simuls, and the games streams (the players'
//! games against each other, and boards side by side with games added to them).

use crate::fixtures;

use std::sync::Arc;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, Request, lichess_service, serve};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::watch::tv_channel_games;
use serde_json::{Value, json};

fn service(base: &str, host: &Arc<Recording>) -> Arc<Lichess> {
    lichess_service(
        base,
        host,
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
    )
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
