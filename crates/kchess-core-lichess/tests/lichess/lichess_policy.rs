//! Lichess request admission: the rate-limit, priority, deadline and accounting rules, over local
//! fixtures.

use crate::fixtures;

use std::sync::Arc;
use std::time::{Duration, Instant};

use fixtures::{Recording, Reply, http_client, serve};
use kchess_contracts::types::UsageKind;
use kchess_core_lichess::lichess::policy::{Lane, Policy, Usage};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

fn policy_with(host: Arc<Recording>, timeout: Duration) -> Arc<Policy> {
    Policy::with_timeout(
        host.clone(),
        host,
        http_client(),
        CancellationToken::new(),
        timeout,
    )
}

/// Traffic counted against nobody.
fn nobody(policy: &Policy) -> Usage {
    policy.usage("", UsageKind::Other)
}

/// Polls `request` once and hands it back still waiting: a request takes its place in the
/// policy's queue on its first poll, so the next step finds it queued. Fails the test if it was
/// admitted at once.
async fn queued<F: std::future::Future + Unpin>(mut request: F) -> F {
    tokio::select! {
        biased;
        _ = &mut request => panic!("admitted at once"),
        () = std::future::ready(()) => {}
    }
    request
}

/// A gzip body as a compressing server sends it.
fn gzipped(text: &str) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(text.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

#[tokio::test]
async fn ordinary_calls_accept_gzip_and_live_streams_ask_for_an_uncompressed_body() {
    let account = r#"{"id":"alice","username":"Alice"}"#;
    let fixture = serve(move |seen| {
        if seen.path() == "/api/account" {
            Reply::Bytes(
                200,
                vec![
                    ("Content-Type", "application/json".into()),
                    ("Content-Encoding", "gzip".into()),
                ],
                gzipped(account),
            )
        } else {
            Reply::Json(200, "{}".into())
        }
    })
    .await;
    let policy = policy_with(Arc::new(Recording::default()), Duration::from_secs(5));
    let client = http_client();
    let cancel = CancellationToken::new();
    let send = |path: &str, lane: Lane| {
        let request = client
            .get(format!("{}{path}", fixture.base))
            .build()
            .unwrap();
        let policy = Arc::clone(&policy);
        let cancel = cancel.clone();
        async move {
            let usage = nobody(&policy);
            policy
                .send(request, lane, &usage, &cancel)
                .await
                .unwrap()
                .response
        }
    };

    // The compressed answer arrives decoded.
    let answer = send("/api/account", Lane::Background).await;
    assert_eq!(answer.text().await.unwrap(), account);
    let encoding = |path: &str| {
        fixture.to(path)[0]
            .header("accept-encoding")
            .map(str::to_string)
    };
    assert!(encoding("/api/account").is_some_and(|value| value.contains("gzip")));

    // A live stream must not wait on a compressor's buffer; a bulk export may.
    let _ = send("/api/stream/event", Lane::Live).await.text().await;
    assert_eq!(encoding("/api/stream/event").as_deref(), Some("identity"));
    let _ = send("/api/games/user/Alice", Lane::Export)
        .await
        .text()
        .await;
    assert!(encoding("/api/games/user/Alice").is_some_and(|value| value.contains("gzip")));
}
