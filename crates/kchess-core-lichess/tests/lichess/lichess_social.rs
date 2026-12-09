//! Lichess's player and game endpoints over local fixtures: every leaderboard's top ten at once,
//! private notes on a player, a game's bookmark set either way, and the games an account
//! imported. The exact request each sends, and the reconnect rule of those made as an account.

use crate::fixtures;

use std::sync::Arc;

use serde_json::json;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, form_fields, lichess_service, serve};
use kchess_contracts::types::PerfType;
use kchess_core_lichess::lichess::accounts::{Lichess, Reply as Outcome};

fn service(base: &str) -> Arc<Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

/// The imported games as Lichess's example sends them, as PGN with the account's login: each
/// game's players, result and date, and its PGN to open.
#[tokio::test]
async fn imported_games_read_from_their_pgn() {
    const IMPORTS: &str = "[Event \"Casual game\"]\n[Site \"https://lichess.org\"]\n\
        [Date \"1858.11.02\"]\n[White \"Paul Morphy\"]\n[Black \"Duke Karl / Count Isouard\"]\n\
        [Result \"1-0\"]\n\n1. e4 e5 2. Nf3 d6 3. d4 Bg4 1-0\n\n\n\
        [Event \"?\"]\n[Date \"????.??.??\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. d4 *\n\n\n\
        [White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n[FEN \"\"]\n\n*\n\n\n\
        [White \"E\"]\n[Black \"F\"]\n[Result \"*\"]\n[SetUp \"1\"]\n\
        [FEN \"8/8/8/8/8/8/1k6/R3K3 w - - 0 1\"]\n\n*\n\n\n";
    let fixture = serve(|_| Reply::Text(200, "application/x-chess-pgn", IMPORTS.into())).await;
    let lichess = service(&fixture.base);
    let Outcome::Done(games) = lichess.imported_games("Alice").await.unwrap() else {
        panic!("the login is connected");
    };
    // White, Black, the result, the event and the date.
    type Read<'a> = (&'a str, &'a str, &'a str, Option<&'a str>, Option<&'a str>);
    let read: Vec<Read> = games
        .iter()
        .map(|game| {
            (
                game.white.as_str(),
                game.black.as_str(),
                game.result.as_str(),
                game.event.as_deref(),
                game.date.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                "Paul Morphy",
                "Duke Karl / Count Isouard",
                "1-0",
                Some("Casual game"),
                Some("1858.11.02")
            ),
            ("A", "B", "*", None, None),
            // A position set up with no moves is a game to open; an empty FEN tag with no moves
            // is nothing (2026-12-02: it was kept as an empty game).
            ("E", "F", "*", None, None),
        ]
    );
    assert!(games[0].pgn.contains("3. d4 Bg4"));
    let sent = &fixture.requests()[0];
    assert_eq!(
        (sent.method.as_str(), sent.target.as_str()),
        ("GET", "/api/games/export/imports")
    );
    assert_eq!(sent.header("accept"), Some("application/x-chess-pgn"));
    assert_eq!(sent.header("authorization"), Some("Bearer lip_alice"));
}

