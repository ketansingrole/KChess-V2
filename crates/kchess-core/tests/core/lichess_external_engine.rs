//! Engines registered on Lichess: an account's list, registering this computer's engine and
//! serving it, renaming and unregistering one, analysing with one, and the provider answering a
//! request with this computer's engine, streamed up as it searches.

use crate::fixtures;
use crate::signed_in;
use crate::support;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{Reply, Request, serve};
use kchess_core::host::Host;
use kchess_core_engine::engine::provider::{Provider, ProviderParts};
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::external_engine::EngineHost;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::{Value, json};
use signed_in::ALICE_LOGIN;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn engine(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "clientSecret": format!("ees_{id}"), "userId": "alice",
            "maxThreads": 4, "maxHash": 512, "variants": ["chess"], "providerData": null })
}

fn body(request: &Request) -> Value {
    serde_json::from_str(&request.body).expect("a JSON body")
}

/// A provider serving the fake engine, logging to `log`, from the engine host at `base`.
fn serving(base: &str, log: &std::path::Path) -> Provider {
    serving_unless(base, log, Arc::new(|| false))
}

/// `serving`, with `blocked` saying whether the person plays a live game.
fn serving_unless(
    base: &str,
    log: &std::path::Path,
    blocked: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Provider {
    serving_through(base, log, blocked, policy())
}

/// A request policy of its own, as each core has.
fn policy() -> Arc<Policy> {
    Policy::new(
        support::host() as Arc<dyn Host>,
        Arc::new(kchess_core_store::usage::Unmetered) as Arc<dyn kchess_core_store::usage::Meter>,
        fixtures::http_client(),
        tokio_util::sync::CancellationToken::new(),
    )
}

/// `serving_unless`, its requests sent through `policy`.
fn serving_through(
    base: &str,
    log: &std::path::Path,
    blocked: Arc<dyn Fn() -> bool + Send + Sync>,
    policy: Arc<Policy>,
) -> Provider {
    let host = support::host();
    let ctx = support::context(&host, support::scheduler(2, false), "search", log);
    let provider = Provider::new(ctx);
    provider.start(
        "provider-secret".to_string(),
        ProviderParts {
            host: Arc::new(EngineHost::new(LichessClient::with_base(base, policy))),
            configured: Arc::new(|| Box::pin(async { Ok(support::fake_path()) })),
            blocked,
        },
    );
    assert!(provider.serving());
    provider
}

/// A provider takes a request, searches it with this computer's engine to the limit asked, and
/// streams the engine's `info` lines and its `bestmove` up as one body.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_provider_streams_its_search_for_a_request() {
    let mut handed = false;
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if !handed => {
            handed = true;
            Reply::Json(
                200,
                json!({ "id": "job1",
                        "work": { "sessionId": "s", "threads": 64, "hash": 99999, "multiPv": 1,
                                  "variant": "chess", "initialFen": START,
                                  "moves": ["e2e4"], "depth": 12 },
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-stream");
    let provider = serving(&fixture.base, &log);
    let answered = fixture.requested("/api/external-engine/work/job1", 1).await;
    let lines: Vec<&str> = answered[0].body.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("info ") && line.contains(" pv ")),
        "{lines:?}"
    );
    assert!(lines.last().unwrap().starts_with("bestmove "), "{lines:?}");
    // The engine searched the request's position, to its depth, within this computer's limits.
    let received = support::received(&log);
    assert!(
        received.contains(&format!("position fen {START} moves e2e4")),
        "{received:?}"
    );
    assert!(
        received.contains(&"go depth 12".to_string()),
        "{received:?}"
    );
    assert!(received.contains(&"setoption name Hash value 1024".to_string()));
    assert!(received.contains(&"setoption name Threads value 2".to_string()));
    assert!(received.contains(&"setoption name UCI_Chess960 value true".to_string()));
    let polls = fixture.to("/api/external-engine/work");
    assert_eq!(
        body(&polls[0]),
        json!({ "providerSecret": "provider-secret" })
    );
    provider.stop();
    assert!(!provider.serving());
}

