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
use kchess_contracts::types::{LichessGame, PerfType, RelationAction, StoredReview};
use kchess_core_lichess::lichess::accounts::{
    AccountRow, CachedValue, Lichess, LichessStore, Reply as Outcome,
};
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::policy::Policy;
use kchess_domain::color::Color;
use serde_json::{Value, json};
use tokio::sync::watch;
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

/// A sync whose download is interrupted by `interrupt`, run from inside the fixture (so the
/// interruption lands while the page is in flight).
async fn interrupted_sync(interrupt: fn(&Lichess)) -> (Arc<MemoryStore>, Result<(), String>) {
    let slot: Arc<OnceLock<Arc<Lichess>>> = Arc::new(OnceLock::new());
    let for_fixture = Arc::clone(&slot);
    let fixture = serve(move |seen| {
        if seen.path() == "/api/games/user/Alice" {
            if let Some(lichess) = for_fixture.get() {
                interrupt(lichess);
            }
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Game", 1, 7_000_000)),
            )
        } else {
            Reply::Json(404, "{}".into())
        }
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
    let outcome = lichess
        .sync_games(Some("Alice"))
        .await
        .map_err(|error| error.message);
    (store, outcome)
}

/// A store that saves reviews only with their page of games: its `save_reviews` refuses, so a sync
/// that wrote reviews on its own would fail.
struct PageOnly(Arc<MemoryStore>);

impl LichessStore for PageOnly {
    fn accounts<'a>(
        &'a self,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<Vec<AccountRow>>> {
        Box::pin(async move { self.0.accounts().await })
    }
    fn dismissed_friends<'a>(
        &'a self,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<Vec<String>>> {
        Box::pin(async move { self.0.dismissed_friends().await })
    }
    fn pending_game_ids<'a>(
        &'a self,
        account: &'a str,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<Vec<String>>> {
        Box::pin(async move { self.0.pending_game_ids(account).await })
    }
    fn save_games_page<'a>(
        &'a self,
        account: &'a str,
        games: &'a [LichessGame],
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move {
            self.0
                .save_games_page(account, games, reviews, current)
                .await
        })
    }
    fn save_games_cursor<'a>(
        &'a self,
        account: &'a str,
        synced_at: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move { self.0.save_games_cursor(account, synced_at, current).await })
    }
    fn read_api_cache<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<Option<CachedValue>>>
    {
        Box::pin(async move { self.0.read_api_cache(key).await })
    }
    fn write_api_cache<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move { self.0.write_api_cache(key, value, current).await })
    }
    fn save_login<'a>(
        &'a self,
        username: &'a str,
        ciphertext: &'a str,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move { self.0.save_login(username, ciphertext, current).await })
    }
    fn save_reviews<'a>(
        &'a self,
        _reviews: &'a [StoredReview],
        _current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<Vec<StoredReview>>>
    {
        Box::pin(async move {
            Err(kchess_contracts::error::CoreError::new(
                "Reviews are saved with their page.",
            ))
        })
    }
    fn save_synced_play_time<'a>(
        &'a self,
        account: &'a str,
        play_time: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move {
            self.0
                .save_synced_play_time(account, play_time, current)
                .await
        })
    }
    fn receives_challenges<'a>(
        &'a self,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<bool>> {
        Box::pin(async move { self.0.receives_challenges().await })
    }
    fn mark_checked<'a>(
        &'a self,
        ids: &'a [String],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move { self.0.mark_checked(ids, current).await })
    }
}

/// One player of an analysed game, as Lichess exports it.
fn analysed_player(name: &str, accuracy: f64) -> Value {
    json!({
        "user": { "id": name, "name": name },
        "rating": 1500,
        "analysis": { "inaccuracy": 0, "mistake": 0, "blunder": 0, "acpl": 10, "accuracy": accuracy }
    })
}

/// A finished game with Lichess's analysis: its page of games carries a review.
fn analysed_game() -> Value {
    let mut game = game_json("abcdefgh", 1_000, "alice", "bob");
    game["players"] = json!({
        "white": analysed_player("alice", 95.0),
        "black": analysed_player("bob", 40.0),
    });
    game["moves"] = json!("e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#");
    game["status"] = json!("mate");
    game["variant"] = json!("standard");
    game["speed"] = json!("blitz");
    game["perf"] = json!("blitz");
    game["analysis"] = json!([
        { "eval": 30 },
        { "eval": 40 },
        { "eval": 20 },
        { "eval": 30 },
        { "eval": 50 },
        { "mate": 1, "best": "g7g6", "variation": "g6 Qf3 Nf6", "judgment": { "name": "Blunder", "comment": "g6 was best." } }
    ]);
    game
}

