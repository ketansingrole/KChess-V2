//! Bulk pairings between connected accounts over a local Lichess: each player's own login goes
//! with the pairing, a player who is not connected sends nothing, and a game's clocks start with
//! both players' logins.

use crate::fixtures::{Reply, serve};
use crate::signed_in::{self, ALICE_LOGIN};
use kchess_core_store::store::games;
use serde_json::{Value, json};

fn bulk() -> Value {
    json!({
        "id": "rd6H425E",
        "games": [{ "id": "efC9e9X2", "white": "alice", "black": "bob" }],
        "variant": "standard", "rated": false,
        "pairAt": 1_793_058_153_917_i64, "startClocksAt": null,
        "scheduledAt": 1_793_058_153_917_i64, "pairedAt": 1_793_058_153_937_i64,
        "clock": { "limit": 300, "increment": 2 },
    })
}

const GAME_PGN: &str = "[Event \"Bulk\"]\n[White \"alice\"]\n[Black \"bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n";

fn pairing(white: &str, black: &str) -> Value {
    json!({
        "pairs": [{ "white": white, "black": black }],
        "clock": { "limit": 300, "increment": 2 },
        "rated": false, "variant": "standard",
        "pairAt": 1_793_058_153_917_i64,
        "rules": ["noAbort", "noRematch"],
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bulk_pairing_carries_every_players_login_and_its_games_come_back() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => Reply::Hang,
        ("POST", "/api/bulk-pairing") => Reply::Json(200, bulk().to_string()),
        ("GET", "/api/bulk-pairing") => Reply::Json(200, json!({ "bulks": [bulk()] }).to_string()),
        ("GET", "/api/bulk-pairing/rd6H425E") => Reply::Json(200, bulk().to_string()),
        ("GET", "/api/bulk-pairing/rd6H425E/games") => {
            Reply::Text(200, "application/x-chess-pgn", GAME_PGN.into())
        }
        _ => Reply::Json(200, json!({ "ok": true }).to_string()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.database_for_tests()
        .write(|c| {
            games::add_account(c.db, "Bob", true)?;
            games::import_token_ciphertext(c.db, Some("Bob"), "lip_bob")
        })
        .unwrap();

    let created = core
        .call(
            "createBulkPairing",
            vec![json!("Alice"), pairing("alice", "bob")],
        )
        .await
        .unwrap();
    assert_eq!(created["id"], json!("rd6H425E"));
    let sent = &fixture.to("/api/bulk-pairing")[0];
    assert_eq!(sent.header("Authorization"), Some(ALICE_LOGIN));
    let form: Vec<(String, String)> = reqwest::Url::parse(&format!("http://form/?{}", sent.body))
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect();
    let field = |name: &str| {
        form.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(field("players"), Some("lip_alice:lip_bob"));
    assert_eq!(field("clock.limit"), Some("300"));
    assert_eq!(field("clock.increment"), Some("2"));
    assert_eq!(field("pairAt"), Some("1793058153917"));
    assert_eq!(field("rules"), Some("noAbort,noRematch"));
    assert_eq!(field("variant"), Some("standard"));

    let listed = core
        .call("bulkPairings", vec![json!("Alice")])
        .await
        .unwrap();
    assert_eq!(listed[0]["games"][0]["black"], json!("bob"));
    assert_eq!(listed[0]["clock"]["limit"], json!(300));
    // One pairing alone, as its own page reads it.
    let shown = core
        .call("bulkPairing", vec![json!("Alice"), json!("rd6H425E")])
        .await
        .unwrap();
    assert_eq!(shown["games"][0]["white"], json!("alice"));
    assert_eq!(
        fixture.to("/api/bulk-pairing/rd6H425E")[0].header("Authorization"),
        Some(ALICE_LOGIN)
    );

    let saved = core
        .call(
            "bulkPairingGames",
            vec![json!("Alice"), json!("rd6H425E"), json!("Club night")],
        )
        .await
        .unwrap();
    assert_eq!(saved["database"]["name"], json!("Club night"));
    assert_eq!(saved["database"]["games"], json!(1));

    core.call(
        "startGameClocks",
        vec![json!("efC9e9X2"), json!("Alice"), json!("Bob")],
    )
    .await
    .unwrap();
    let start = &fixture.to("/api/challenge/efC9e9X2/start-clocks")[0];
    assert_eq!(start.query("token1").as_deref(), Some("lip_alice"));
    assert_eq!(start.query("token2").as_deref(), Some("lip_bob"));
    // The logins in its query never reach the log.
    let logs = profile.host.logs.lock().unwrap().join("\n");
    assert!(!logs.contains("lip_bob"), "{logs}");
}

/// A player who is not a connected account has no login here: nothing is sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_player_not_connected_here_is_refused_before_anything_is_sent() {
    let fixture = serve(|seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ => Reply::Json(200, bulk().to_string()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let refused = core
        .call(
            "createBulkPairing",
            vec![json!("Alice"), pairing("Alice", "Carol")],
        )
        .await
        .unwrap_err();
    assert_eq!(refused.message, "Connect @Carol in KChess to pair them.");
    let clocks = core
        .call(
            "startGameClocks",
            vec![json!("efC9e9X2"), json!("Alice"), json!("Carol")],
        )
        .await
        .unwrap_err();
    assert_eq!(clocks.message, "Connect @Carol in KChess to pair them.");
    assert!(fixture.to("/api/bulk-pairing").is_empty());
    assert!(
        fixture
            .to("/api/challenge/efC9e9X2/start-clocks")
            .is_empty()
    );
}

/// The checks of a pairing: each player once (but in correspondence), never against
/// themselves, a clock or days, and a message with the game's link.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pairing_lichess_would_refuse_is_refused_here() {
    let fixture = serve(|_| Reply::Hang).await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let mut twice = pairing("Alice", "Bob");
    twice["pairs"] = json!([
        { "white": "Alice", "black": "Bob" },
        { "white": "Bob", "black": "Carol" },
    ]);
    let mut themselves = pairing("Alice", "alice");
    let mut no_link = pairing("Alice", "Bob");
    no_link["message"] = json!("Good luck!");
    let mut no_clock = pairing("Alice", "Bob");
    no_clock.as_object_mut().unwrap().remove("clock");
    for (sent, refusal) in [
        (&mut twice, "Each player plays one game."),
        (&mut themselves, "A player can't play themselves."),
        (
            &mut no_link,
            "The message needs {game}, where the game's link goes.",
        ),
        (&mut no_clock, "Choose a clock or days per move."),
    ] {
        let error = core
            .call("createBulkPairing", vec![json!("Alice"), sent.clone()])
            .await
            .unwrap_err();
        assert_eq!(error.message, refusal);
    }
    // Correspondence games may pair a player twice.
    twice.as_object_mut().unwrap().remove("clock");
    twice["days"] = json!(3);
    let error = core
        .call("createBulkPairing", vec![json!("Alice"), twice])
        .await
        .unwrap_err();
    assert_eq!(error.message, "Connect @Bob in KChess to pair them.");
}
