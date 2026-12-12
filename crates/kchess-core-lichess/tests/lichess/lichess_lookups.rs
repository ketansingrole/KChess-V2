//! Position explorer and cloud evaluation
//! over local fixtures: the lookup scenarios, the explorer and the cloud evaluation rules.

use crate::fixtures;

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{Recording, Reply, http_client, serve};
use kchess_contracts::types::{LookupOptions, PositionLookupKind as Kind};
use kchess_core_base::net::{Answer, Http, Transport, answer};
use kchess_core_lichess::lichess::client::http_client_builder;
use kchess_core_lichess::lichess::lookups::{
    Endpoints, LOOKUP_TIMEOUT, LookupCache, PositionLookups,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const INITIAL: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Default)]
struct MemoryCache {
    values: Mutex<HashMap<String, Value>>,
}

impl LookupCache for MemoryCache {
    fn read<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<Option<Value>>> {
        Box::pin(async move { Ok(self.values.lock().unwrap().get(key).cloned()) })
    }

    fn write<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
    ) -> futures_util::future::BoxFuture<'a, kchess_contracts::error::Result<()>> {
        Box::pin(async move {
            self.values
                .lock()
                .unwrap()
                .insert(key.to_string(), value.clone());
            Ok(())
        })
    }
}

/// A lookup service whose endpoints are the fixture, with a settable clock.
struct Lookups {
    service: PositionLookups,
    _cache: Arc<MemoryCache>,
    clock: Arc<AtomicI64>,
}

fn lookups(base: &str, start: i64) -> Lookups {
    lookups_with(base, start, CancellationToken::new(), LOOKUP_TIMEOUT)
}

/// `lookups` ended by `lifetime`, with each answer given at most `timeout`.
fn lookups_with(base: &str, start: i64, lifetime: CancellationToken, timeout: Duration) -> Lookups {
    lookups_through(http_client().into(), base, start, lifetime, timeout)
}

/// `lookups` sending through `http`.
fn lookups_over(http: Http, base: &str, start: i64) -> Lookups {
    lookups_through(http, base, start, CancellationToken::new(), LOOKUP_TIMEOUT)
}

fn lookups_through(
    http: Http,
    base: &str,
    start: i64,
    lifetime: CancellationToken,
    timeout: Duration,
) -> Lookups {
    let cache = Arc::new(MemoryCache::default());
    let clock = Arc::new(AtomicI64::new(start));
    let endpoints = Endpoints {
        explorer: base.to_string(),
        tablebase: base.to_string(),
        wikibooks: format!("{base}/wikibooks/w/api.php"),
    };
    let now_clock = Arc::clone(&clock);
    let service = PositionLookups::new(
        Arc::new(Recording::default()),
        http,
        endpoints,
        Arc::clone(&cache) as Arc<dyn LookupCache>,
        Arc::new(move || now_clock.load(Ordering::SeqCst)),
        lifetime,
        timeout,
    );
    Lookups {
        service,
        _cache: cache,
        clock,
    }
}

/// Explorer filters as a frontend sends them.
fn options(sent: Value) -> LookupOptions {
    serde_json::from_value(sent).expect("filters")
}

/// A line of UCI moves, as the opening pages ask for it.
fn line(moves: &[&str]) -> Vec<String> {
    moves.iter().map(|uci| (*uci).to_string()).collect()
}

fn opening_body() -> Value {
    json!({ "moves": [{ "uci": "e2e4", "white": 100, "draws": 20, "black": 50 }] })
}

/// Lichess in the test's process: the first request is refused with a 429 and a 30-second
/// Retry-After, and every later one answered with `body`. Answered in place, never over a
/// socket, so a paused clock moves on only when the test moves it.
struct Limited {
    body: Value,
    asked: Arc<AtomicUsize>,
}

impl Transport for Limited {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let url = request.url().clone();
        let first = self.asked.fetch_add(1, Ordering::SeqCst) == 0;
        let (status, headers, body) = if first {
            (429, &[("retry-after", "30")][..], "{}".to_string())
        } else {
            (
                200,
                &[("content-type", "application/json")][..],
                self.body.to_string(),
            )
        };
        let answered = answer(
            url,
            status,
            headers,
            futures_util::stream::iter([Ok(body.into())]),
        );
        Box::pin(async move { answered })
    }
}

/// A lookup 429 pauses that origin for its Retry-After, timed on Tokio's clock: on a paused
/// clock it ends when the test has moved the clock on 30 seconds, and the wall clock, set back
/// an hour meanwhile, changes nothing. The cooldowns were once timed on the wall clock, the
/// one that stamps the saved lookups: a paused test clock never ended them, and a computer's
/// clock set back kept the explorer or the tablebase refused for as long as it went back.
#[tokio::test(start_paused = true)]
async fn a_lookup_429_pauses_its_origin_for_its_retry_after_on_the_tokio_clock() {
    let cases = [
        (Kind::Opening, INITIAL, opening_body()),
        (
            Kind::Tablebase,
            "7k/8/8/8/8/8/8/K7 w - - 0 1",
            json!({ "category": "unknown", "dtz": null, "moves": [] }),
        ),
    ];
    for (kind, fen, body) in cases {
        let asked = Arc::new(AtomicUsize::new(0));
        let transport = Limited {
            body,
            asked: Arc::clone(&asked),
        };
        let http = Http::build(
            http_client_builder(),
            None,
            None,
            Some(Arc::new(transport) as Arc<dyn kchess_core_base::net::Transport>),
        )
        .unwrap();
        let lookups = lookups_over(http, "http://lookups.test", 1_000_000_000);
        let limited = lookups.service.lookup(kind, fen, None).await.unwrap_err();
        assert!(
            limited.message.contains("30 seconds"),
            "{kind:?}: {}",
            limited.message
        );
        // The wall clock goes back an hour: the cooldown neither lengthens nor ends.
        lookups
            .clock
            .store(1_000_000_000 - 3_600_000, Ordering::SeqCst);
        tokio::time::advance(Duration::from_secs(20)).await;
        let waiting = lookups.service.lookup(kind, fen, None).await.unwrap_err();
        assert!(
            waiting.message.contains("10 seconds"),
            "{kind:?}: {}",
            waiting.message
        );
        if kind == Kind::Opening {
            // Nor does the opening page's history ask during the cooldown.
            assert!(
                lookups
                    .service
                    .opening_popularity(&line(&["e2e4"]))
                    .await
                    .is_err()
            );
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1, "{kind:?}");
        tokio::time::advance(Duration::from_secs(10)).await;
        let result = lookups.service.lookup(kind, fen, None).await.unwrap();
        assert!(!result.cached, "{kind:?}");
        assert_eq!(asked.load(Ordering::SeqCst), 2, "{kind:?}");
    }
}

#[tokio::test]
async fn asks_the_masters_database_and_lists_its_top_games() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "white": 10,
                "draws": 5,
                "black": 5,
                "moves": [{ "uci": "e2e4", "white": 10, "draws": 5, "black": 5 }],
                "topGames": [{
                    "id": "AbCdEfGh",
                    "winner": "white",
                    "white": { "name": "Carlsen", "rating": 2850 },
                    "black": { "name": "Caruana", "rating": 2800 },
                    "year": 2019,
                    "uci": "e2e4"
                }]
            })
            .to_string(),
        )
    })
    .await;
    let lookups = lookups(&fixture.base, 1_000);
    let result = lookups
        .service
        .lookup(
            Kind::Masters,
            INITIAL,
            Some(&options(json!({ "since": "2000-01" }))),
        )
        .await
        .unwrap();
    let request = &fixture.requests()[0];
    assert!(request.target.contains("/masters"));
    assert_eq!(request.query("since").as_deref(), Some("2000"));
    assert_eq!(result.saved.total, Some(20));
    crate::support::wire::assert_wire("positionLookup.masters", &result);
    let game = &result.saved.games.as_ref().unwrap()[0];
    assert_eq!(game.white, "Carlsen");
    assert_eq!(game.san.as_deref(), Some("e4"));
    assert_eq!(game.winner, Some(kchess_domain::color::Color::White));
}

struct Unanswered {
    open: Arc<AtomicUsize>,
}

struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Transport for Unanswered {
    fn execute(&self, _: reqwest::Request) -> Answer {
        self.open.fetch_add(1, Ordering::SeqCst);
        let open = Open(Arc::clone(&self.open));
        Box::pin(async move {
            let _open = open;
            std::future::pending().await
        })
    }
}

#[tokio::test(start_paused = true)]
async fn a_lookup_its_caller_leaves_stops_asking_lichess() {
    let open = Arc::new(AtomicUsize::new(0));
    let http = Http::build(
        http_client_builder(),
        None,
        None,
        Some(Arc::new(Unanswered {
            open: Arc::clone(&open),
        }) as Arc<dyn Transport>),
    )
    .unwrap();
    let lookups = Arc::new(lookups_over(http, "http://lookups.test", 1_000_000_000));
    let asking = Arc::clone(&lookups);
    let left =
        tokio::spawn(async move { asking.service.lookup(Kind::Opening, INITIAL, None).await });
    while open.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    left.abort();
    let _ = left.await;
    assert_eq!(
        open.load(Ordering::SeqCst),
        0,
        "the request outlived its lookup"
    );
}

#[tokio::test]
async fn a_line_past_a_missing_wikibooks_page_asks_for_none_of_its_own() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({ "query": { "pages": [{ "ns": 0, "title": "Missing", "missing": true }] } })
                .to_string(),
        )
    })
    .await;
    let lookups = lookups(&fixture.base, 1_000);
    let shuffle: Vec<&str> = ["g1f3", "g8f6", "f3g1", "f6g8"]
        .into_iter()
        .cycle()
        .take(42)
        .collect();
    let deep = lookups
        .service
        .opening_description(&line(&shuffle))
        .await
        .unwrap();
    assert!(deep.is_none());
    assert_eq!(
        fixture.requests().len(),
        1,
        "a line past 40 plies is looked up"
    );

    assert!(
        lookups
            .service
            .opening_description(&line(&["e2e4"]))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(fixture.requests().len(), 2);
    assert!(
        lookups
            .service
            .opening_description(&line(&["e2e4", "e7e5"]))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        fixture.requests().len(),
        2,
        "Chess_Opening_Theory/1._e4 has no page, so neither has 1...e5 under it"
    );
}
