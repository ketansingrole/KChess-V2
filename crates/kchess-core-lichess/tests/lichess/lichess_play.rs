//! Play beyond the board's seek over local fixtures: a game link made and withdrawn as the
//! account, a challenge read by its link, and the bots online.

use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, capabilities_for, http_client, ndjson, serve,
};
use kchess_contracts::Variant;
use kchess_contracts::types::{ChallengeColor, GameLinks, OnlineBot, OnlineOptions};
use kchess_core_lichess::lichess::accounts::{Lichess, Reply as Outcome};
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::json;
use tokio_util::sync::CancellationToken;

fn service(base: &str, tokens: Arc<MemoryTokens>) -> Arc<Lichess> {
    let host = Arc::new(Recording::default());
    let policy = Policy::with_timeout(
        Arc::clone(&host) as Arc<dyn kchess_core_lichess::host::Host>,
        Arc::clone(&host) as Arc<dyn kchess_core_lichess::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, Arc::clone(&policy));
    Arc::new(Lichess::new(
        client,
        capabilities_for(&host),
        MemoryStore::with_accounts(&[("Alice", true)]),
        tokens,
        host as Arc<dyn kchess_core_lichess::host::Host>,
    ))
}

fn options() -> OnlineOptions {
    OnlineOptions {
        minutes: 10,
        increment: 5,
        days: None,
        variant: Some(Variant::Chess960),
        fen: None,
        color: ChallengeColor::White,
        rated: true,
        target: None,
        account: Some("Alice".into()),
        ai_level: None,
    }
}

/// A game link is made as the account, with the clock, variant and rating asked for and no
/// colour (each colour has its own link), and is withdrawn as the account.
#[tokio::test]
async fn a_game_link_is_made_and_withdrawn_as_the_account() {
    let fixture = serve(|seen| match seen.path() {
        "/api/challenge/open" => Reply::Json(
            200,
            json!({
                "id": "Bm9vM8bj", "url": "https://lichess.org/Bm9vM8bj", "status": "created",
                "challenger": null, "destUser": null,
                "urlWhite": "https://lichess.org/Bm9vM8bj?color=white",
                "urlBlack": "https://lichess.org/Bm9vM8bj?color=black",
            })
            .to_string(),
        ),
        "/api/challenge/Gone0000/cancel" => {
            Reply::Json(404, json!({ "error": "Not found" }).to_string())
        }
        _ => Reply::Json(200, json!({ "ok": true }).to_string()),
    })
    .await;
    let lichess = service(&fixture.base, MemoryTokens::with(&[("Alice", "lip_alice")]));
    let made = lichess.create_game_link("Alice", &options()).await.unwrap();
    assert_eq!(
        made,
        Outcome::Done(GameLinks {
            id: "Bm9vM8bj".into(),
            url: "https://lichess.org/Bm9vM8bj".into(),
            url_white: "https://lichess.org/Bm9vM8bj?color=white".into(),
            url_black: "https://lichess.org/Bm9vM8bj?color=black".into(),
        })
    );
    let asked = fixture.to("/api/challenge/open");
    assert_eq!(asked[0].method, "POST");
    assert_eq!(asked[0].header("Authorization"), Some("Bearer lip_alice"));
    assert_eq!(
        asked[0].body,
        "clock.limit=600&clock.increment=5&rated=true&variant=chess960"
    );
    // Correspondence: days a move instead of a clock.
    let by_post = OnlineOptions {
        days: Some(3),
        variant: None,
        rated: false,
        ..options()
    };
    lichess.create_game_link("Alice", &by_post).await.unwrap();
    assert_eq!(
        fixture.to("/api/challenge/open")[1].body,
        "days=3&rated=false"
    );

    let withdrawn = lichess.cancel_game_link("Alice", "Bm9vM8bj").await.unwrap();
    assert_eq!(withdrawn, Outcome::Done(true));
    let cancel = fixture.to("/api/challenge/Bm9vM8bj/cancel");
    assert_eq!(cancel[0].method, "POST");
    assert_eq!(cancel[0].header("Authorization"), Some("Bearer lip_alice"));
    // A link someone joined, or that expired, is gone already: nothing is left to withdraw. Its
    // failure once kept the link on the page for good.
    let gone = lichess.cancel_game_link("Alice", "Gone0000").await.unwrap();
    assert_eq!(gone, Outcome::Done(false));
}

/// A game link names no opponent: one asked for with a player or the computer sends nothing.
#[tokio::test]
async fn a_game_link_with_an_opponent_is_refused_before_lichess_is_asked() {
    let fixture = serve(|_| Reply::Json(200, "{}".into())).await;
    let lichess = service(&fixture.base, MemoryTokens::with(&[("Alice", "lip_alice")]));
    for options in [
        OnlineOptions {
            target: Some("Bob".into()),
            ..options()
        },
        OnlineOptions {
            ai_level: Some(3),
            ..options()
        },
    ] {
        let refused = lichess.create_game_link("Alice", &options).await;
        assert_eq!(refused.unwrap_err().message, "A game link has no opponent.");
    }
    assert!(fixture.requests().is_empty());
}

/// A login Lichess refuses, or none at all, asks to reconnect for every call made as the
/// account; without a login nothing is sent.
#[tokio::test]
async fn account_calls_ask_to_reconnect_when_the_login_is_refused_or_missing() {
    let fixture = serve(|_| Reply::Json(403, r#"{"error":"Missing scope"}"#.into())).await;
    let lichess = service(&fixture.base, MemoryTokens::with(&[("Alice", "lip_old")]));
    assert_eq!(
        lichess.create_game_link("Alice", &options()).await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(
        lichess.cancel_game_link("Alice", "Bm9vM8bj").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(
        lichess.show_challenge("Alice", "Chal1234").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(fixture.requests().len(), 3);

    let none = serve(|_| Reply::Json(200, "{}".into())).await;
    let lichess = service(&none.base, MemoryTokens::with(&[]));
    assert_eq!(
        lichess.show_challenge("Alice", "Chal1234").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert!(none.requests().is_empty());
}

/// A challenge's link is read as the account, which may see a challenge sent to it.
#[tokio::test]
async fn a_challenge_is_read_by_its_link_as_the_account() {
    let challenge = json!({ "id": "Chal1234", "status": "created", "direction": "in" });
    let answer = challenge.clone();
    let fixture = serve(move |_| Reply::Json(200, answer.to_string())).await;
    let lichess = service(&fixture.base, MemoryTokens::with(&[("Alice", "lip_alice")]));
    let shown = lichess.show_challenge("Alice", "Chal1234").await.unwrap();
    assert_eq!(shown, Outcome::Done(challenge));
    let asked = fixture.to("/api/challenge/Chal1234/show");
    assert_eq!(asked[0].method, "GET");
    assert_eq!(asked[0].header("Authorization"), Some("Bearer lip_alice"));
}

/// The bots online are public: asked for without a login, each with its title and the ratings
/// KChess can play it at; a closed or flagged account is left out.
#[tokio::test]
async fn the_bots_online_are_listed_without_a_login() {
    let fixture = serve(|_| {
        Reply::Text(
            200,
            "application/x-ndjson",
            ndjson(&[
                json!({ "id": "maia1", "username": "maia1", "title": "BOT",
                        "perfs": { "bullet": { "rating": 1543 }, "blitz": { "rating": 1342 },
                                   "rapid": { "rating": 1560 }, "classical": { "rating": 1693 } } }),
                json!({ "id": "newbot", "username": "NewBot", "title": "BOT" }),
                json!({ "id": "badbot", "username": "BadBot", "title": "BOT",
                        "tosViolation": true }),
            ]),
        )
    })
    .await;
    let lichess = service(&fixture.base, MemoryTokens::with(&[("Alice", "lip_alice")]));
    let bots = lichess.online_bots().await.unwrap();
    assert_eq!(
        bots,
        [
            OnlineBot {
                username: "maia1".into(),
                title: Some("BOT".into()),
                blitz: Some(1342),
                rapid: Some(1560),
                classical: Some(1693),
            },
            OnlineBot {
                username: "NewBot".into(),
                title: Some("BOT".into()),
                blitz: None,
                rapid: None,
                classical: None,
            },
        ]
    );
    let asked = fixture.to("/api/bot/online");
    assert_eq!(asked[0].method, "GET");
    assert_eq!(asked[0].query("nb").as_deref(), Some("50"));
    assert_eq!(asked[0].header("Authorization"), None);
}
