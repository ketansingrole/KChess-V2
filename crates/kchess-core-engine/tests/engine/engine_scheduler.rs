//! The shared engine budget: one lease at a time, in priority order.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

use futures_util::poll;
use kchess_contracts::error::CoreError;
use kchess_core_engine::engine::scheduler::{Priority, Scheduler};
use kchess_core_engine::engine::uci::search_cancelled;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn preempts_lower_priority_work_and_releases_queued_work_in_priority_order() {
    let scheduler = Scheduler::with_budget(1, || false);
    let review = CancellationToken::new();
    let release = scheduler
        .acquire(Priority::Review, &review)
        .await
        .expect("first lease");

    // One poll queues each acquisition: the waiter is in line before its first await.
    let analysis_token = CancellationToken::new();
    let analysis = scheduler.acquire(Priority::Analysis, &analysis_token);
    tokio::pin!(analysis);
    assert!(poll!(&mut analysis).is_pending());
    assert!(review.is_cancelled(), "analysis preempts the review");

    let computer_token = CancellationToken::new();
    let computer = scheduler.acquire(Priority::Computer, &computer_token);
    tokio::pin!(computer);
    assert!(poll!(&mut computer).is_pending());
    assert!(!analysis_token.is_cancelled(), "a waiter is not preempted");

    drop(release);
    let release_computer = computer.await.expect("computer lease");
    assert!(
        poll!(&mut analysis).is_pending(),
        "analysis waits while the computer holds the budget"
    );

    drop(release_computer);
    let Poll::Ready(release_analysis) = poll!(&mut analysis) else {
        panic!("analysis is granted once the computer is done");
    };
    drop(release_analysis.expect("analysis lease"));
}

#[tokio::test]
async fn an_aborted_signal_never_starts_work() {
    let scheduler = Scheduler::with_budget(1, || false);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let ran = AtomicUsize::new(0);
    let result = scheduler
        .with_lease(Priority::Review, &cancel, async {
            ran.fetch_add(1, Ordering::SeqCst);
            Ok::<(), CoreError>(())
        })
        .await;
    assert!(result.is_err());
    assert_eq!(ran.load(Ordering::SeqCst), 0);
}

