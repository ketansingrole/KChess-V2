//! Spawned work that panics must still end the way failed work does. tokio catches a task's
//! panic and drops it, so a loop that reports its own end (a stream's last state, an engine's
//! failure) would otherwise stop silently and leave its owner waiting. The panic hook
//! (`panics.rs`) has already logged the panic; these helpers let the owner report it.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::task::{Context, Poll, Waker};

use futures_util::FutureExt;

use kchess_contracts::error::CoreError;

/// The message of work stopped because its caller cancelled it.
pub const ABORTED: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_OPERATION_WAS_ABORTED;

/// The error of work stopped because its caller cancelled it.
pub fn aborted() -> CoreError {
    CoreError::aborted(ABORTED)
}

/// Starts `work` here and now, and hands back the rest of it to await or spawn.
///
/// A spawned task first runs whenever a worker picks it up, so two calls spawned one after the
/// other can start in either order: a stop sent before a start could reach the engine after it.
/// What runs `work` up to its first wait here keeps the order its caller made the calls in.
/// The rest runs wherever the returned future is awaited, which polls `work` again with its own
/// waker before it waits.
pub fn started<F>(work: F) -> impl Future<Output = F::Output> + Send + 'static + use<F>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let mut work = Box::pin(work);
    // Past tokio's budget for this task, a lock or a queue answers "not yet" without taking a
    // place in line, which would give the order away.
    let first = tokio::task::unconstrained(work.as_mut())
        .poll_unpin(&mut Context::from_waker(Waker::noop()));
    async move {
        match first {
            Poll::Ready(output) => output,
            Poll::Pending => work.await,
        }
    }
}

/// `work` panicked; the panic hook has logged where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panicked;

/// Runs `work`, turning a panic inside it into `Err(Panicked)`.
pub async fn caught<T>(work: impl Future<Output = T>) -> Result<T, Panicked> {
    AssertUnwindSafe(work)
        .catch_unwind()
        .await
        .map_err(|_| Panicked)
}

/// The value behind a mutex, even when a holder panicked (`kchess_host::lock`, which says why).
pub use kchess_host::lock;

/// One async lock per key, made when first asked for and forgotten once no one holds it: work on
/// one thing (a folder, a study) takes turns, work on two runs side by side. Usually a `static`,
/// since the thing is shared by every core of the process.
pub struct KeyedLocks<K> {
    locks: std::sync::Mutex<std::collections::BTreeMap<K, std::sync::Weak<tokio::sync::Mutex<()>>>>,
}

impl<K: Ord> KeyedLocks<K> {
    pub const fn new() -> KeyedLocks<K> {
        KeyedLocks {
            locks: std::sync::Mutex::new(std::collections::BTreeMap::new()),
        }
    }

    /// The lock of `key`: the one already held or waited for, or a new one. Keep it for as long
    /// as the turn lasts; the map keeps only locks someone still has.
    pub fn of(&self, key: K) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        let mut locks = lock(&self.locks);
        locks.retain(|_, held| held.strong_count() > 0);
        if let Some(held) = locks.get(&key).and_then(std::sync::Weak::upgrade) {
            return held;
        }
        let made = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        locks.insert(key, std::sync::Arc::downgrade(&made));
        made
    }
}

impl<K: Ord> Default for KeyedLocks<K> {
    fn default() -> KeyedLocks<K> {
        KeyedLocks::new()
    }
}

/// Runs its closure when dropped: bookkeeping a call adds before an `.await` and must undo after
/// it, on every path. A call whose future is dropped (a socket client cancels it or disconnects,
/// which aborts its task) never reaches the code after the `.await`.
pub struct OnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(undo) = self.0.take() {
            undo();
        }
    }
}

/// `undo` runs when the returned guard is dropped.
pub fn on_drop<F: FnOnce()>(undo: F) -> OnDrop<F> {
    OnDrop(Some(undo))
}

/// What a core's background work belongs to: every task spawned while one of its calls runs, or
/// from such a task, is the core's, and closing the core stops it and waits for it to end
/// (`Scope::close`). Before, background work (a watch of the accounts, a download's progress, a
/// sync a call left running) was spawned detached and could outlive the core it wrote to.
#[derive(Clone, Default)]
pub struct Scope {
    inner: std::sync::Arc<ScopeInner>,
}

#[derive(Default)]
struct ScopeInner {
    tracker: tokio_util::task::TaskTracker,
    /// The tasks still running, to stop on close; finished ones are let go as new ones come.
    running: std::sync::Mutex<Vec<tokio::task::AbortHandle>>,
    closed: std::sync::atomic::AtomicBool,
}

tokio::task_local! {
    static SCOPE: Scope;
}

impl Scope {
    /// Runs `work` in this scope: what it spawns (`spawn`) is this scope's.
    pub async fn run<F: Future>(&self, work: F) -> F::Output {
        SCOPE.scope(self.clone(), work).await
    }

    /// Spawns `work` as this scope's: it runs in this scope (what it spawns is the scope's too),
    /// and closing the scope stops it. Spawned after the close, it is stopped at once.
    pub(crate) fn spawn<F>(&self, work: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let scope = self.clone();
        let task = self
            .inner
            .tracker
            .spawn(async move { SCOPE.scope(scope, work).await });
        let mut running = lock(&self.inner.running);
        running.retain(|task| !task.is_finished());
        if self.inner.closed.load(std::sync::atomic::Ordering::SeqCst) {
            task.abort();
        } else {
            running.push(task.abort_handle());
        }
        task
    }

    /// Stops every task of this scope and waits for each to end; later ones stop at once.
    pub async fn close(&self) {
        self.inner
            .closed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        for task in lock(&self.inner.running).drain(..) {
            task.abort();
        }
        self.inner.tracker.close();
        self.inner.tracker.wait().await;
    }

    /// Runs `work`, which does not wait, in this scope: what it spawns is this scope's.
    pub fn enter<T>(&self, work: impl FnOnce() -> T) -> T {
        SCOPE.sync_scope(self.clone(), work)
    }

    /// How many of its tasks have not ended.
    pub fn running(&self) -> usize {
        self.inner.tracker.len()
    }
}

/// Spawns `work` in the scope of the code spawning it (`Scope`): a core's call or one of its
/// tasks, which the core's close stops and waits for. Outside any (a test of one service, the
/// core still opening) it is spawned on its own, as `tokio::spawn` does.
pub fn spawn<F>(work: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match SCOPE.try_with(Scope::clone) {
        Ok(scope) => scope.spawn(work),
        // The one spawn that belongs to no scope: there is none to belong to.
        Err(_) => tokio::spawn(work),
    }
}

/// `spawn` on `runtime`, for code that holds a runtime's handle rather than running on it.
pub fn spawn_on<F>(runtime: &tokio::runtime::Handle, work: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let _entered = runtime.enter();
    spawn(work)
}

/// Detached work in its scope (`spawn`): `on_panic` runs if `work` panics.
pub fn spawn_guarded(
    work: impl Future<Output = ()> + Send + 'static,
    on_panic: impl FnOnce() + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    spawn(async move {
        if caught(work).await.is_err() {
            on_panic();
        }
    })
}

/// The answer of a run going, once it has one.
type Answer<T> = tokio::sync::watch::Receiver<Option<T>>;

/// Runs by key, one at a time: a run asked for while one of its key is going joins it and
/// answers with its result. A forgotten key starts afresh on the next run, while the run going
/// still answers those waiting on it.
pub struct SingleFlight<T> {
    runs: std::sync::Mutex<std::collections::HashMap<String, (u64, Answer<T>)>>,
    next: std::sync::atomic::AtomicU64,
}

impl<T> Default for SingleFlight<T> {
    fn default() -> Self {
        SingleFlight {
            runs: std::sync::Mutex::new(std::collections::HashMap::new()),
            next: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Busy;

impl<T: Clone> SingleFlight<T> {
    pub async fn run(&self, key: &str, run: impl Future<Output = T>) -> T {
        let Ok(result) = self
            .admitted(key, |_| Ok::<(), std::convert::Infallible>(()), run)
            .await;
        result
    }

    pub async fn run_within(
        &self,
        key: &str,
        limit: usize,
        run: impl Future<Output = T>,
    ) -> Result<T, Busy> {
        self.admitted(
            key,
            |running| if running < limit { Ok(()) } else { Err(Busy) },
            run,
        )
        .await
    }

    async fn admitted<E>(
        &self,
        key: &str,
        admit: impl Fn(usize) -> Result<(), E>,
        run: impl Future<Output = T>,
    ) -> Result<T, E> {
        let (generation, send) = loop {
            let joined = {
                let mut runs = lock(&self.runs);
                match runs.get(key) {
                    Some((_, outcome)) => outcome.clone(),
                    None => {
                        admit(runs.len())?;
                        let generation =
                            self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let (send, receive) = tokio::sync::watch::channel(None);
                        runs.insert(key.to_string(), (generation, receive));
                        break (generation, send);
                    }
                }
            };
            if let Some(result) = answer(joined).await {
                return Ok(result);
            }
        };
        let forget = on_drop(|| {
            let mut runs = lock(&self.runs);
            if runs
                .get(key)
                .is_some_and(|(current, _)| *current == generation)
            {
                runs.remove(key);
            }
        });
        let result = run.await;
        drop(forget);
        let _ = send.send(Some(result.clone()));
        Ok(result)
    }

    /// Later runs of `key` start afresh.
    pub fn forget(&self, key: &str) {
        lock(&self.runs).remove(key);
    }

    /// The keys running now.
    pub fn running(&self) -> Vec<String> {
        lock(&self.runs).keys().cloned().collect()
    }
}

async fn answer<T: Clone>(mut outcome: Answer<T>) -> Option<T> {
    loop {
        if let Some(result) = outcome.borrow().clone() {
            return Some(result);
        }
        outcome.changed().await.ok()?;
    }
}

#[cfg(test)]
mod tests {
    use super::{Busy, SingleFlight};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn runs_of_one_key_at_once_share_one_answer() {
        let flight = Arc::new(SingleFlight::<usize>::default());
        let started = Arc::new(AtomicUsize::new(0));
        let (open, gate) = tokio::sync::watch::channel(false);
        let run = |flight: Arc<SingleFlight<usize>>| {
            let (started, mut gate) = (Arc::clone(&started), gate.clone());
            tokio::spawn(async move {
                flight
                    .run("key", async move {
                        let _ = gate.wait_for(|open| *open).await;
                        started.fetch_add(1, Ordering::SeqCst) + 7
                    })
                    .await
            })
        };
        let first = run(Arc::clone(&flight));
        while flight.running().is_empty() {
            tokio::task::yield_now().await;
        }
        let second = run(Arc::clone(&flight));
        tokio::task::yield_now().await;
        let _ = open.send(true);
        assert_eq!(first.await.unwrap(), 7);
        assert_eq!(second.await.unwrap(), 7);
        assert_eq!(started.load(Ordering::SeqCst), 1);
        assert!(flight.running().is_empty());
    }

    #[tokio::test]
    async fn a_waiter_takes_over_a_run_whose_caller_went_away() {
        let flight = Arc::new(SingleFlight::<&str>::default());
        let leader = tokio::spawn({
            let flight = Arc::clone(&flight);
            async move { flight.run("key", std::future::pending()).await }
        });
        while flight.running().is_empty() {
            tokio::task::yield_now().await;
        }
        let waiter = tokio::spawn({
            let flight = Arc::clone(&flight);
            async move { flight.run("key", async { "its own" }).await }
        });
        tokio::task::yield_now().await;
        leader.abort();
        assert_eq!(waiter.await.unwrap(), "its own");
        assert!(flight.running().is_empty());
        assert_eq!(flight.run("key", async { "afresh" }).await, "afresh");
    }

    #[tokio::test]
    async fn a_bounded_flight_refuses_a_new_key_past_its_limit_but_joins_a_running_one() {
        let flight = Arc::new(SingleFlight::<u8>::default());
        let (open, gate) = tokio::sync::watch::channel(false);
        let held = tokio::spawn({
            let (flight, mut gate) = (Arc::clone(&flight), gate.clone());
            async move {
                flight
                    .run_within("held", 1, async move {
                        let _ = gate.wait_for(|open| *open).await;
                        1
                    })
                    .await
            }
        });
        while flight.running().is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(flight.run_within("other", 1, async { 2 }).await, Err(Busy));
        let joined = tokio::spawn({
            let flight = Arc::clone(&flight);
            async move { flight.run_within("held", 1, async { 3 }).await }
        });
        tokio::task::yield_now().await;
        let _ = open.send(true);
        assert_eq!(held.await.unwrap(), Ok(1));
        assert_eq!(joined.await.unwrap(), Ok(1));
        assert_eq!(flight.run_within("other", 1, async { 2 }).await, Ok(2));
    }

    /// A Windows checkout ends lines with "\r\n": a search for "\n#[cfg(test)]\nmod tests"
    /// never found the test module there, so its tests' spawns counted as the core's
    /// (`the_core_spawns_only_in_its_scope`, Windows CI).
    #[test]
    fn a_sources_tests_are_found_whatever_its_line_endings() {
        for ending in ["\n", "\r\n"] {
            let text = [
                "fn work() {}",
                "#[cfg(test)]",
                "mod tests {",
                "    spawn();",
                "}",
            ]
            .join(ending);
            assert_eq!(
                crate::source_scan::before_tests(&text),
                ["fn work() {}"],
                "{ending:?}"
            );
        }
    }

    /// The core keeps one map of locks by key, `KeyedLocks`: the engines' folders and Lichess's
    /// studies each wrote their own until #696. No source of the core holds another map of
    /// locks or turns.
    #[test]
    fn the_core_keeps_one_map_of_keyed_locks() {
        let found = crate::source_scan::lines_matching(&["tasks.rs"], |line| {
            line.contains("Map<")
                && ["Mutex<()>", "Semaphore", "RwLock<()>"]
                    .iter()
                    .any(|turn| line.contains(turn))
        });
        assert!(found.is_empty(), "a keyed-lock map of its own: {found:#?}");
    }

    /// A poisoned lock is reached one way, `lock`, which says why the core does it: no source of
    /// the core reaches inside one itself, and none locks a `std::sync::Mutex` but through it.
    /// The core recovered a poisoned lock three ways: reaching inside (since #696, only through
    /// `lock`), skipping the work (`.lock().ok()`, `if let Ok(..) = ….lock()`), which left a
    /// closed watch running and a profile claimed for good, or failing every later call
    /// (`.map_err`). A lock held as the `Result` `lock()` returns (`let _turn = m.lock();`) is
    /// found too.
    #[test]
    fn the_core_reaches_a_poisoned_lock_only_through_lock() {
        let found =
            crate::source_scan::lines_matching(&["tasks.rs"], |line| line.contains("PoisonError"));
        assert!(
            found.is_empty(),
            "a poisoned lock reached by hand: {found:#?}"
        );
        let found = crate::source_scan::chains_matching(&["tasks.rs"], |chain| {
            // The store's connection is the one lock with a policy of its own: a call that
            // panicked holding it may have left its transaction open, so the connection is
            // dropped (`sql::usable_connection`).
            chain != "let mut db = match slot.lock() {" && locks_by_hand(chain)
        });
        assert!(found.is_empty(), "a lock taken by hand: {found:#?}");
    }

    /// Whether `chain` locks a `std::sync::Mutex` itself: a `.lock()` not awaited (a tokio lock)
    /// and not a type's own `self.lock()`, which goes through `lock`.
    fn locks_by_hand(chain: &str) -> bool {
        chain.match_indices(".lock()").any(|(at, _)| {
            !chain[at..].starts_with(".lock().await") && !chain[..at].ends_with("self")
        })
    }

    /// Every task the core spawns belongs to its scope: no source of the core spawns with
    /// `tokio::spawn` or a runtime's `spawn` outside its tests, so closing the core stops all
    /// of its work. Use `tasks::spawn` (or `spawn_on`).
    #[test]
    fn the_core_spawns_only_in_its_scope() {
        let found = crate::source_scan::lines_matching(&["tasks.rs"], |line| {
            line.contains("tokio::spawn(")
                || line.contains("tokio::task::spawn(")
                || line.contains("runtime.spawn(")
        });
        assert!(
            found.is_empty(),
            "spawned outside the core's scope: {found:#?}"
        );
    }
}
