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

/// `GET /api/player`: each category's list, in Lichess's order, without a login; a key that is
/// no rating category is left out.
#[tokio::test]
async fn top_players_read_every_category_at_once() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "bullet": [
                    { "id": "ediz_gurel", "username": "Ediz_Gurel", "title": "GM",
                      "perfs": { "bullet": { "rating": 3349, "progress": -11 } } },
                    { "id": "mfishka", "username": "MFishka",
                      "perfs": { "bullet": { "rating": 3318, "progress": 6 } } },
                ],
                "atomic": [
                    { "id": "a", "username": "Atomist", "perfs": { "atomic": { "rating": 2500 } } },
                ],
                "somethingNew": [
                    { "id": "b", "username": "Nobody", "perfs": { "somethingNew": { "rating": 1 } } },
                ],
            })
            .to_string(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
    let lists = lichess.top_players().await.unwrap();
    let perfs: Vec<PerfType> = lists.iter().map(|list| list.perf).collect();
    assert_eq!(perfs, [PerfType::Bullet, PerfType::Atomic]);
    let bullet: Vec<(&str, Option<&str>, f64, f64)> = lists[0]
        .players
        .iter()
        .map(|entry| {
            (
                entry.username.as_str(),
                entry.title.as_deref(),
                entry.rating,
                entry.progress,
            )
        })
        .collect();
    assert_eq!(
        bullet,
        [
            ("Ediz_Gurel", Some("GM"), 3349.0, -11.0),
            ("MFishka", None, 3318.0, 6.0)
        ]
    );
    let sent = &fixture.requests()[0];
    assert_eq!(
        (sent.method.as_str(), sent.target.as_str()),
        ("GET", "/api/player")
    );
    assert!(sent.header("authorization").is_none());
}

/// Notes are read and added as the account: the read newest first, the note sent as Lichess's
/// form field, once.
#[tokio::test]
async fn notes_are_read_and_added_as_the_account() {
    let fixture = serve(|seen| match seen.method.as_str() {
        "GET" => Reply::Json(
            200,
            json!([
                { "from": { "id": "alice", "name": "Alice" }, "to": { "id": "bob", "name": "Bob" },
                  "text": "plays the London", "date": 1_000 },
                { "from": { "id": "alice", "name": "Alice" }, "to": { "id": "bob", "name": "Bob" },
                  "text": "strong in endgames", "date": 2_000 },
            ])
            .to_string(),
        ),
        _ => Reply::Json(200, json!({ "ok": true }).to_string()),
    })
    .await;
    let lichess = service(&fixture.base);
    let Outcome::Done(notes) = lichess.player_notes("Alice", "Bob").await.unwrap() else {
        panic!("the login is connected");
    };
    let read: Vec<(&str, i64)> = notes
        .iter()
        .map(|note| (note.text.as_str(), note.date))
        .collect();
    assert_eq!(
        read,
        [("strong in endgames", 2_000), ("plays the London", 1_000)]
    );
    assert_eq!(
        lichess
            .add_player_note("Alice", "Bob", "likes 1. b3")
            .await
            .unwrap(),
        Outcome::Done(())
    );
    let sent: Vec<(String, String)> = fixture
        .requests()
        .iter()
        .map(|seen| (seen.method.clone(), seen.target.clone()))
        .collect();
    assert_eq!(
        sent,
        [
            ("GET".to_string(), "/api/user/Bob/note".to_string()),
            ("POST".to_string(), "/api/user/Bob/note".to_string())
        ]
    );
    let added = &fixture.requests()[1];
    assert_eq!(
        form_fields(&added.body),
        [("text".to_string(), "likes 1. b3".to_string())]
    );
    for seen in fixture.requests() {
        assert_eq!(seen.header("authorization"), Some("Bearer lip_alice"));
    }
}

/// A refused login asks to reconnect, and an account without one sends nothing; a note that
/// fails is not sent again.
#[tokio::test]
async fn notes_without_a_working_login_ask_to_reconnect() {
    let fixture = serve(|_| Reply::Json(401, "{}".into())).await;
    let lichess = service(&fixture.base);
    assert_eq!(
        lichess.player_notes("Alice", "Bob").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(
        lichess.add_player_note("Alice", "Bob", "hi").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(
        lichess.player_notes("Carol", "Bob").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(fixture.requests().len(), 2);
    let fixture = serve(|_| Reply::Json(500, "{}".into())).await;
    let lichess = service(&fixture.base);
    assert!(lichess.add_player_note("Alice", "Bob", "hi").await.is_err());
    assert_eq!(fixture.requests().len(), 1, "a note is never sent twice");
}

/// The bookmark is set, never toggled: Lichess's `v` says which way, so the toggle on screen and
/// Lichess's list cannot drift apart. A failure is not sent again.
#[tokio::test]
async fn a_bookmark_is_set_either_way_explicitly() {
    let fixture = serve(|_| Reply::Text(204, "text/plain", String::new())).await;
    let lichess = service(&fixture.base);
    assert_eq!(
        lichess
            .set_bookmark("Alice", "abcdEFGH", true)
            .await
            .unwrap(),
        Outcome::Done(())
    );
    assert_eq!(
        lichess
            .set_bookmark("Alice", "abcdEFGH", false)
            .await
            .unwrap(),
        Outcome::Done(())
    );
    let sent: Vec<(String, String)> = fixture
        .requests()
        .iter()
        .map(|seen| (seen.method.clone(), seen.target.clone()))
        .collect();
    assert_eq!(
        sent,
        [
            ("POST".to_string(), "/bookmark/abcdEFGH?v=true".to_string()),
            ("POST".to_string(), "/bookmark/abcdEFGH?v=false".to_string())
        ]
    );
    assert_eq!(
        fixture.requests()[0].header("authorization"),
        Some("Bearer lip_alice")
    );
    let fixture = serve(|_| Reply::Json(500, "{}".into())).await;
    let lichess = service(&fixture.base);
    assert!(
        lichess
            .set_bookmark("Alice", "abcdEFGH", true)
            .await
            .is_err()
    );
    assert_eq!(
        fixture.requests().len(),
        1,
        "a bookmark is never sent twice"
    );
    let fixture = serve(|_| Reply::Json(401, "{}".into())).await;
    let lichess = service(&fixture.base);
    assert_eq!(
        lichess
            .set_bookmark("Alice", "abcdEFGH", true)
            .await
            .unwrap(),
        Outcome::NeedsReconnect
    );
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

/// An account that imported many games: the newest hundred are kept, and the download stops there.
#[tokio::test]
async fn imported_games_keep_the_newest_hundred() {
    let many: String = (0..150)
        .map(|n| format!("[Event \"Game {n}\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 *\n\n\n"))
        .collect();
    let fixture = serve(move |_| Reply::Text(200, "application/x-chess-pgn", many.clone())).await;
    let lichess = service(&fixture.base);
    let Outcome::Done(games) = lichess.imported_games("Alice").await.unwrap() else {
        panic!("the login is connected");
    };
    assert_eq!(games.len(), 100);
    assert_eq!(games[0].event.as_deref(), Some("Game 0"));
    assert_eq!(games[99].event.as_deref(), Some("Game 99"));
}
