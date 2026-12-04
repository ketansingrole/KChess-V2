//! UCI failure recovery, maintenance and the
//! exit guarantees, against the scripted fake engine (`tests/support/fake_uci.rs`).

use crate::support;

#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

#[cfg(unix)]
use kchess_contracts::error::CoreError;
#[cfg(unix)]
use kchess_core_engine::engine::uci::EngineHub;
use kchess_core_engine::engine::uci::{DEFAULT_DEADLINE, UciController, search_cancelled};
#[cfg(unix)]
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// The handshake deadline for an engine that answers: the core's own (`DEFAULT_DEADLINE`). None of
/// these tests is about the deadline, which counts the process's start too: a loaded Windows runner
/// took over 2 s to start the fake engine (CI 2026-11-18), past the 2 s these tests once used.
const HANDSHAKE: Duration = DEFAULT_DEADLINE;

async fn cancel_after(token: &CancellationToken, delay: Duration) {
    tokio::time::sleep(delay).await;
    token.cancel();
}

#[tokio::test]
async fn bounds_a_silent_startup_and_terminates_its_process() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(
        &hub,
        support::fake("silent", None),
        Duration::from_millis(20),
    )
    .expect("spawn the fake engine");
    let error = engine.ready().await.unwrap_err();
    assert!(error.message.contains("timed out"), "{}", error.message);
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the timed-out engine process exits");
}

#[tokio::test]
async fn rejects_an_ignored_readiness_request() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(
        &hub,
        support::fake("no-readyok", None),
        Duration::from_millis(20),
    )
    .expect("spawn the fake engine");
    let error = engine.ready().await.unwrap_err();
    assert!(error.message.contains("timed out"), "{}", error.message);
}

/// A line longer than the limit is not read in pieces as if each were a line: the engine fails
/// with invalid output, though a valid `uciok` follows it.
#[tokio::test]
async fn fails_an_engine_whose_line_runs_past_the_limit() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("long-line", None), HANDSHAKE)
        .expect("spawn the fake engine");
    let error = engine.ready().await.unwrap_err();
    assert_eq!(error.message, "Invalid engine output.");
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the failed engine process exits");
}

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

#[tokio::test]
async fn cancels_an_active_search_after_the_stop_acknowledgment() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("stop-ack", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let token = CancellationToken::new();
    let (result, ()) = tokio::join!(
        engine.search("go infinite", |_line: &str| {}, None, Some(&token)),
        cancel_after(&token, Duration::from_millis(20)),
    );
    let error = result.unwrap_err();
    assert_eq!(error, search_cancelled());
    assert!(error.aborted, "a cancelled search is an AbortError");
    engine.close();
}

/// A search cancelled as the engine finishes is cancelled, whichever the controller hears first:
/// the engine's `bestmove` could win the race with the stop, and a stopped analysis was
/// published as completed.
#[tokio::test]
async fn a_search_cancelled_as_it_finishes_is_cancelled() {
    let host = support::host();
    let hub = support::hub(&host);
    for _ in 0..20 {
        let engine = UciController::start(&hub, support::fake("search", None), HANDSHAKE)
            .expect("spawn the fake engine");
        engine.ready().await.expect("handshake");
        let token = CancellationToken::new();
        let cancels = token.clone();
        // Cancelled on the search's last line, its `bestmove` right behind it.
        let result = engine
            .search(
                "go depth 1",
                move |line: &str| {
                    if line.starts_with("info") {
                        cancels.cancel();
                    }
                },
                None,
                Some(&token),
            )
            .await;
        assert_eq!(result.unwrap_err(), search_cancelled());
        engine.close();
    }
}

/// A search whose future is dropped (its client went away and the call was aborted) still has a
/// `bestmove` on the way, which would answer the next search on the process: the engine is
/// failed and stopped, so the next search starts a fresh one.
#[tokio::test]
async fn a_dropped_search_retires_its_engine() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("stop-ack", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let mut search = Box::pin(engine.search("go infinite", |_line: &str| {}, None, None));
    tokio::select! {
        biased;
        _ = &mut search => panic!("an infinite search does not end by itself"),
        () = tokio::time::sleep(Duration::from_millis(20)) => {}
    }
    drop(search);
    assert_eq!(engine.failed(), Some(search_cancelled()));
    let next = engine
        .search("go movetime 1", |_line: &str| {}, None, None)
        .await
        .unwrap_err();
    assert_eq!(next, search_cancelled());
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the retired engine process exits");
}

#[tokio::test]
async fn kills_a_search_that_ignores_stop_instead_of_waiting_indefinitely() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("stop-ignore", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let token = CancellationToken::new();
    let (result, ()) = tokio::join!(
        engine.search("go infinite", |_line: &str| {}, None, Some(&token)),
        cancel_after(&token, Duration::from_millis(20)),
    );
    let error = result.unwrap_err();
    assert!(error.message.contains("did not stop"), "{}", error.message);
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the engine that ignored stop is terminated");
}

#[tokio::test]
async fn rejects_a_bounded_search_with_no_bestmove() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("handshake", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let error = engine
        .search(
            "go movetime 1",
            |_line: &str| {},
            Some(Duration::from_millis(20)),
            None,
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("timed out"), "{}", error.message);
    assert!(
        host.logged("Engine command timed out: go timeoutMs=20"),
        "the timeout is logged with the command name only"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn waits_for_process_exit_before_replacement_and_blocks_new_engines_until_it_finishes() {
    let host = support::host();
    let hub = Arc::new(support::hub(&host));
    // The engine ignores SIGTERM: maintenance has to wait for the SIGKILL escalation.
    let engine = UciController::start(&hub, support::fake("ignore-term", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");

    let replaced = Arc::new(AtomicBool::new(false));
    let (release, released) = oneshot::channel::<()>();
    let operation = {
        let hub = Arc::clone(&hub);
        let replaced = Arc::clone(&replaced);
        tokio::spawn(async move {
            maintained(&hub, move || async move {
                replaced.store(true, Ordering::SeqCst);
                let _ = released.await;
                Ok::<(), CoreError>(())
            })
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !replaced.load(Ordering::SeqCst),
        "the replacement waits for the engine to exit"
    );
    let blocked = hub.assert_available().unwrap_err();
    assert_eq!(
        blocked.message,
        "Stockfish is being updated. Retry shortly."
    );

    support::until("the replacement to start", || {
        replaced.load(Ordering::SeqCst)
    })
    .await;
    assert!(
        hub.assert_available().is_err(),
        "still blocked while the replacement runs"
    );
    release.send(()).expect("release the replacement");
    operation
        .await
        .expect("join")
        .expect("maintenance succeeds");
    hub.assert_available()
        .expect("available again after maintenance");

    let failed = maintained(&hub, || async {
        Err::<(), _>(CoreError::new("replacement failed"))
    })
    .await;
    assert_eq!(failed.unwrap_err().message, "replacement failed");
    hub.assert_available()
        .expect("a failed replacement also clears the flag");
}

#[cfg(unix)]
#[tokio::test]
async fn retains_the_executable_when_an_engine_will_not_exit_before_the_maintenance_deadline() {
    let host = support::host();
    // Shorter than the 1 s SIGKILL escalation, so the engine is still running at the deadline.
    let hub = support::hub(&host).with_exit_deadline(Duration::from_millis(100));
    let engine = UciController::start(&hub, support::fake("ignore-term", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");

    let calls = AtomicUsize::new(0);
    let operation = maintained(&hub, || {
        calls.fetch_add(1, Ordering::SeqCst);
        async { Ok::<(), CoreError>(()) }
    })
    .await;
    let error = operation.unwrap_err();
    assert!(
        error.message.contains("previous engine was retained"),
        "{}",
        error.message
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the executable is not replaced"
    );
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the SIGKILL escalation ends the engine");
}

#[cfg(unix)]
/// `action` run with every engine stopped and new ones refused, as an engine replacement runs.
async fn maintained<T, Fut: std::future::Future<Output = Result<T, CoreError>>>(
    hub: &EngineHub,
    action: impl FnOnce() -> Fut,
) -> Result<T, CoreError> {
    let _hold = hub.suspend(|| {}).await?;
    action().await
}
