//! Accounts, profiles and game sync over local fixtures: the
//! sync and export-authentication scenarios (paging,
//! cursor, pending games, sync cancelled by logout or removal, token fallback), plus the
//! reconnect, stale-token, profile-cache and log-redaction rules.

use crate::fixtures;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, capabilities_for, game_json, http_client, ndjson,
    serve,
};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub(crate) fn service(
    base: &str,
    host: &Arc<Recording>,
    store: Arc<MemoryStore>,
    tokens: Arc<MemoryTokens>,
) -> Arc<Lichess> {
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn kchess_core_base::host::Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, Arc::clone(&policy));
    Arc::new(Lichess::new(
        client,
        capabilities_for(host),
        store,
        tokens,
        Arc::clone(host) as Arc<dyn kchess_core_base::host::Host>,
    ))
}

fn page_of(prefix: &str, count: usize, first_created: i64) -> Vec<Value> {
    (0..count)
        .map(|i| {
            game_json(
                &format!("{prefix}{i:04}"),
                first_created - i as i64,
                "Alice",
                "Bob",
            )
        })
        .collect()
}

#[tokio::test]
async fn syncing_pages_backwards_and_saves_each_page() {
    let fixture = serve(|seen| {
        if seen.query("until").is_none() {
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Newer", 1000, 10_000_000)),
            )
        } else {
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Older", 5, 9_000_000)),
            )
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let tokens = MemoryTokens::with(&[("Alice", "lip_alice")]);
    let lichess = service(&fixture.base, &host, Arc::clone(&store), tokens);

    lichess.sync_games(Some("Alice")).await.unwrap();

    let pages = fixture.to("/api/games/user/Alice");
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].query("ongoing").as_deref(), Some("true"));
    assert_eq!(pages[0].query("max").as_deref(), Some("1000"));
    assert_eq!(pages[1].query("until").as_deref(), Some("9999001"));
    assert!(
        pages
            .iter()
            .all(|seen| seen.header("authorization") == Some("Bearer lip_alice"))
    );
    assert_eq!(store.games.lock().unwrap().len(), 1005);
    assert!(store.cursors.lock().unwrap().contains_key("alice"));
}

/// 2026-11-15: the sync read its accounts, then waited on the players' play times, and only then
/// took the account's epoch: data cleared meanwhile went unseen, and the sync went on from the
/// cursor read before the clear, so the older games never came back.
#[tokio::test]
async fn data_cleared_while_the_play_times_are_read_stops_the_sync() {
    let slot: Arc<OnceLock<Arc<Lichess>>> = Arc::new(OnceLock::new());
    let for_fixture = Arc::clone(&slot);
    let fixture = serve(move |seen| match seen.path() {
        "/api/users" => {
            if let Some(lichess) = for_fixture.get() {
                lichess.cancel_account_syncs(&["Alice".to_string()]);
            }
            Reply::Json(
                200,
                json!([{ "username": "Alice", "playTime": { "total": 10 } }]).to_string(),
            )
        }
        "/api/games/user/Alice" => Reply::Text(
            200,
            "application/x-ndjson",
            ndjson(&page_of("Game", 1, 7_000_000)),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );
    let _ = slot.set(Arc::clone(&lichess));
    let outcome = lichess.sync_games(Some("Alice")).await;
    assert_eq!(outcome.unwrap_err().message, "Sync was cancelled.");
    assert!(store.games.lock().unwrap().is_empty());
    assert!(store.cursors.lock().unwrap().is_empty());
}
