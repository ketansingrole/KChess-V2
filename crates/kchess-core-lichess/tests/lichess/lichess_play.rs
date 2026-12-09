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
        Arc::clone(&host) as Arc<dyn kchess_core_base::host::Host>,
        Arc::clone(&host) as Arc<dyn kchess_core_store::usage::Meter>,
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
        host as Arc<dyn kchess_core_base::host::Host>,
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

