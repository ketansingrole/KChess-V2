//! How the engine services reach the rest of the core: the battery reading the scheduler
//! consults, the database the review queue stores through, the host the reviews talk to
//! (settings, accounts, Lichess, events), and the handoff that suspends engines while an
//! executable is replaced.
//!
//! The battery reading never makes a lease wait: a refresh reads the OS in the background and
//! the next lease uses whatever reading has arrived.

use kchess_contracts::CoreEvent;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;

use tokio_util::sync::CancellationToken;

use super::analysis::Analysis;
use super::managed::{EngineGuard, EngineHandoff};
use super::review::{
    Pause, ReviewHost, ReviewSettings, ReviewStatus, ReviewUpdate, Reviews, StoredReview,
};
use super::scheduler::Power;
use super::search::Search;
use super::uci::EngineHub;
use crate::capabilities::Capabilities;
use crate::host::Host;
use crate::store::{Database, chesscom, games};
use kchess_contracts::error::Result;

/// How often the battery reading is refreshed while the core runs.
#[cfg(not(test))]
const REFRESH_EVERY: Duration = Duration::from_secs(15);
#[cfg(test)]
const REFRESH_EVERY: Duration = Duration::from_millis(10);

/// How the battery is read: `crate::power::on_battery` outside tests.
pub(crate) type PowerReader = Arc<dyn Fn() -> bool + Send + Sync>;

/// The battery reading the scheduler consults. A refresh reads the OS once at a time, on a
/// blocking thread.
///
/// Intentionally stale-tolerant: refreshed at most every 15 s and before each lease without
/// waiting, never blocking lease admission. A plug/unplug flip mid-queue uses the last reading
/// (at most 2 threads on battery until refresh).
pub struct Battery {
    value: AtomicBool,
    refreshing: AtomicBool,
    closed: AtomicBool,
    /// Ends the refresh loop the moment the core closes rather than at its next tick.
    stopped: CancellationToken,
    read: PowerReader,
}

impl Battery {
    /// The computer's own battery.
    pub fn new() -> Arc<Battery> {
        Battery::reading(Arc::new(crate::power::on_battery))
    }

    pub(crate) fn reading(read: PowerReader) -> Arc<Battery> {
        Arc::new(Battery {
            value: AtomicBool::new(false),
            refreshing: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            stopped: CancellationToken::new(),
            read,
        })
    }

    /// The latest reading.
    pub(crate) fn value(&self) -> bool {
        self.value.load(Ordering::SeqCst)
    }

    /// Reads the battery without waiting for the reading. A refresh already in flight is not
    /// repeated. Outside a runtime, or once closed, nothing is read.
    pub fn refresh(self: &Arc<Self>) {
        if self.closed.load(Ordering::SeqCst) || self.refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            self.refreshing.store(false, Ordering::SeqCst);
            return;
        };
        let battery = Arc::clone(self);
        runtime.spawn_blocking(move || {
            battery.value.store((battery.read)(), Ordering::SeqCst);
            battery.refreshing.store(false, Ordering::SeqCst);
        });
    }

    /// Refreshes the reading on a slow interval until the core closes or is dropped.
    pub fn start_refreshing(self: &Arc<Self>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let weak: Weak<Battery> = Arc::downgrade(self);
        let stopped = self.stopped.clone();
        crate::tasks::spawn_on(&runtime, async move {
            loop {
                tokio::select! {
                    () = stopped.cancelled() => return,
                    () = tokio::time::sleep(REFRESH_EVERY) => {}
                }
                let Some(battery) = weak.upgrade() else {
                    return;
                };
                if battery.closed.load(Ordering::SeqCst) {
                    return;
                }
                battery.refresh();
            }
        });
    }

    /// Stops refreshing; the last reading stays.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.stopped.cancel();
    }
}

impl Drop for Battery {
    fn drop(&mut self) {
        self.stopped.cancel();
    }
}

impl Power for Arc<Battery> {
    fn on_battery(&self) -> bool {
        self.value()
    }

    fn refresh(&self) {
        Battery::refresh(self);
    }
}

/// Asks Lichess for its analysis of these games of an account (`ReviewHost::fetch_lichess`):
/// the core's Lichess client, which this crate does not build.
pub type FetchLichess =
    Arc<dyn Fn(String, Vec<String>) -> BoxFuture<'static, Result<Vec<StoredReview>>> + Send + Sync>;

/// The review queue's host: settings and accounts from the store, the busy
/// state from the engines and online play, Lichess through the core, and updates and status as
/// `review:update` and `review:status` events.
pub struct ReviewBridge {
    pub database: Arc<Database>,
    pub host: Arc<dyn Host>,
    pub capabilities: Arc<Capabilities>,
    /// Fetches Lichess's analysis of games to review.
    pub fetch_lichess: FetchLichess,
    pub search: Search,
    pub analysis: Analysis,
    /// Whether a live online game (or its recovery) is in progress, read when the queue works.
    pub online: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl ReviewHost for ReviewBridge {
    fn settings(&self) -> BoxFuture<'_, Result<ReviewSettings>> {
        Box::pin(async move {
            let settings = self
                .database
                .read_async(|ctx| games::get_settings(ctx.db))
                .await?
                .core;
            Ok(ReviewSettings {
                review_auto: settings.review_auto,
                review_on_battery: settings.review_on_battery,
                engine_path: settings.engine_path,
            })
        })
    }

    fn accounts(&self) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move {
            let data = self
                .database
                .read_async(|ctx| games::load_app_data(ctx.db))
                .await?;
            // Your own accounts: the connected ones, or the first one added when none is, and
            // every Chess.com player added (they are added by name, as your own).
            let mut own: Vec<String> = data
                .accounts
                .iter()
                .filter(|account| account.connected)
                .map(|account| account.username.clone())
                .collect();
            if own.is_empty() {
                own.extend(
                    data.accounts
                        .into_iter()
                        .take(1)
                        .map(|account| account.username),
                );
            }
            let chesscom = self
                .database
                .read_async(|ctx| chesscom::accounts(ctx.db))
                .await?;
            own.extend(
                chesscom
                    .iter()
                    .map(|row| kchess_domain::chesscom::account_of(&row.username)),
            );
            Ok(own)
        })
    }

    fn busy(&self) -> Option<Pause> {
        if (self.online)() {
            Some(Pause::Online)
        } else if self.analysis.analysis_running() || self.search.computer_playing(60_000) {
            // The computer opponent counts as busy for a minute after its move: the game goes on.
            Some(Pause::Engine)
        } else {
            None
        }
    }

    fn fetch_lichess(
        &self,
        account: &str,
        ids: &[String],
    ) -> BoxFuture<'_, Result<Vec<StoredReview>>> {
        (self.fetch_lichess)(account.to_string(), ids.to_vec())
    }

    fn update(&self, update: ReviewUpdate) {
        self.emit(CoreEvent::ReviewUpdate(Box::new(update)));
    }

    fn status(&self, status: ReviewStatus) {
        self.emit(CoreEvent::ReviewStatus(status));
    }
}

impl ReviewBridge {
    fn emit(&self, event: CoreEvent) {
        self.host.emit(event);
    }
}

/// How long an engine replacement, or closing the core, waits for a stopped analysis to end after
/// its engine exited.
pub const SETTLE_DEADLINE: Duration = super::uci::EXIT_DEADLINE;

/// The engine owners a replacement of the executable stops: the computer's search, the analysis
/// engine and the review engine. Their processes must have exited before the file changes.
pub struct EngineOwners {
    pub hub: Arc<EngineHub>,
    pub search: Search,
    pub analysis: Analysis,
    pub reviews: Reviews,
}

impl EngineHandoff for EngineOwners {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>> {
        Box::pin(async move {
            let hold = self
                .hub
                .suspend(|| super::stop_engines(&self.search, &self.analysis, &self.reviews, true))
                .await?;
            // The engines have exited; the stopped analysis also ends (its final `interrupted`
            // update sent, no longer running) before the executable changes. Waiting only for
            // the processes left it still winding down when a slow CI run published the
            // replacement. Bounded: with its engine gone it ends at once.
            let _ = tokio::time::timeout(SETTLE_DEADLINE, self.analysis.settled()).await;
            Ok(Box::new(hold) as EngineGuard)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scheduler::{Priority, Scheduler};
    use std::sync::atomic::AtomicUsize;

    /// A battery that reads `on`, and counts its readings.
    fn battery(on: bool) -> (Arc<AtomicUsize>, Arc<Battery>) {
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reads);
        let battery = Battery::reading(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            on
        }));
        (reads, battery)
    }

    /// Waits until the battery has been read.
    async fn read(reads: &AtomicUsize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while reads.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("the battery was read");
    }

    /// A lease refreshes the reading the scheduler consults, and a battery reading limits the
    /// threads the next one may use.
    #[tokio::test]
    async fn a_lease_reads_the_battery_for_the_next() {
        let (reads, battery) = battery(true);
        let scheduler = Scheduler::with_budget(4, Arc::clone(&battery));
        assert_eq!(scheduler.search_threads(), 4, "unread: plugged in");
        let lease = scheduler
            .acquire(Priority::Analysis, &CancellationToken::new())
            .await
            .unwrap();
        read(&reads).await;
        drop(lease);
        tokio::time::timeout(Duration::from_secs(5), async {
            while !battery.value() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the reading arrived");
        assert_eq!(scheduler.search_threads(), 2);
    }

    #[tokio::test]
    async fn the_reading_is_refreshed_while_the_core_runs() {
        let (reads, battery) = battery(false);
        battery.start_refreshing();
        read(&reads).await;
        battery.close();
    }

    /// 2026-11-10, CI on Windows: a core's battery refresh, spawned by its first call, ran only
    /// after the core had closed and then waited 30 s on the host, so cores opened and closed in
    /// a row were still held (`tests/memory.rs`, `cores_opened_and_closed`). A closed battery
    /// reads nothing more.
    #[tokio::test]
    async fn a_closed_battery_reads_nothing_more() {
        let (reads, battery) = battery(true);
        battery.close();
        battery.refresh();
        battery.start_refreshing();
        tokio::time::sleep(REFRESH_EVERY * 5).await;
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        assert!(!battery.value());
    }
}
