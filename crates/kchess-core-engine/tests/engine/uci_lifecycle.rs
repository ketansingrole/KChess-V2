//! UCI failure recovery, maintenance and the
//! exit guarantees, against the scripted fake engine (`tests/support/fake_uci.rs`).

use crate::support;

use std::time::Duration;

use kchess_core_engine::engine::uci::{DEFAULT_DEADLINE, UciController};

/// The handshake deadline for an engine that answers: the core's own (`DEFAULT_DEADLINE`). None of
/// these tests is about the deadline, which counts the process's start too: a loaded Windows runner
/// took over 2 s to start the fake engine (CI 2026-11-18), past the 2 s these tests once used.
const HANDSHAKE: Duration = DEFAULT_DEADLINE;

/// 2026-11-15: an engine that closed its output but kept running left an infinite search
/// waiting forever, holding the engine from every review. The search fails, and the process goes.
#[cfg(unix)]
#[tokio::test]
async fn fails_a_search_whose_engine_closes_its_output_and_keeps_running() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("mute", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let searched = tokio::time::timeout(
        Duration::from_secs(10),
        engine.search("go infinite", |_line: &str| {}, None, None),
    )
    .await
    .expect("the search ends");
    assert_eq!(
        searched.unwrap_err().message,
        "The engine stopped answering."
    );
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the mute engine process exits");
}
