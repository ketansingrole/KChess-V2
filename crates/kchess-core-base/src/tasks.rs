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
pub const ABORTED: &str = "This operation was aborted";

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

/// The value behind `mutex`, even when a holder panicked. Google's Rust style guide says never to
/// reach inside a poisoned mutex; the core does on purpose. A panic in spawned work is logged and
/// reported as a failure (`caught`) and the core keeps serving, so a lock that every later request
/// shares (the Lichess counters, an engine's pipes, the online state) must not fail them all.
/// Every holder leaves its data whole between statements, so what a panic leaves is usable.
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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

    /// How many keys have a lock someone still has.
    #[cfg(test)]
    fn held(&self) -> usize {
        lock(&self.locks)
            .values()
            .filter(|held| held.strong_count() > 0)
            .count()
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

impl<T: Clone> SingleFlight<T> {
    /// `run`'s result, or that of the run of `key` already going; `cancelled` when that one was
    /// dropped before it answered.
    pub async fn run(
        &self,
        key: &str,
        run: impl Future<Output = T>,
        cancelled: impl Fn() -> T,
    ) -> T {
        let generation = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (send, receive) = tokio::sync::watch::channel(None);
        // Looked up and added under one lock: two callers that each found no run going both
        // started one.
        let joined = {
            let mut runs = lock(&self.runs);
            match runs.get(key) {
                Some((_, outcome)) => Some(outcome.clone()),
                None => {
                    runs.insert(key.to_string(), (generation, receive));
                    None
                }
            }
        };
        if let Some(mut outcome) = joined {
            loop {
                if let Some(result) = outcome.borrow().clone() {
                    return result;
                }
                if outcome.changed().await.is_err() {
                    return cancelled();
                }
            }
        }
        // Forgotten however the run ends: a cancelled call once left its entry behind, and every
        // later run of its key joined it and failed at once.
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
        result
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// What a scope's task spawns is the scope's too, however deep; closing stops all of it and
    /// waits, and work spawned after the close is stopped at once.
    #[tokio::test]
    async fn a_scope_stops_its_tasks_and_theirs() {
        let scope = Scope::default();
        let (inner, spawned) = tokio::sync::oneshot::channel();
        let outer = scope.spawn(async move {
            let nested = spawn(std::future::pending::<()>());
            let _ = inner.send(nested);
            std::future::pending::<()>().await;
        });
        let nested = spawned.await.expect("the nested task");
        assert_eq!(scope.running(), 2);
        scope.close().await;
        assert!(outer.await.is_err_and(|ended| ended.is_cancelled()));
        assert!(nested.await.is_err_and(|ended| ended.is_cancelled()));
        assert_eq!(scope.running(), 0);
        let late = scope.enter(|| spawn(async { 7 }));
        assert!(late.await.is_err_and(|ended| ended.is_cancelled()));
    }

    /// Outside any scope, work is spawned on its own, as `tokio::spawn` does.
    #[tokio::test]
    async fn outside_a_scope_work_runs_on_its_own() {
        assert_eq!(spawn(async { 7 }).await.expect("ran"), 7);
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

    /// One key's work takes turns, two keys' run side by side, and a key no one holds is
    /// forgotten.
    #[tokio::test]
    async fn keyed_locks_take_turns_per_key() {
        let locks = KeyedLocks::<String>::new();
        let first = locks.of("a".into());
        let held = first.lock().await;
        assert!(
            locks.of("a".into()).try_lock().is_err(),
            "the same key waits"
        );
        assert!(locks.of("b".into()).try_lock().is_ok(), "another key runs");
        drop(held);
        assert!(locks.of("a".into()).try_lock().is_ok());
        assert_eq!(locks.held(), 1);
        drop(first);
        assert_eq!(locks.held(), 0);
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

    #[test]
    fn a_lock_by_hand_is_told_from_one_through_lock() {
        for by_hand in [
            "let held = self.state.lock().ok();",
            "if let Ok(mut slot) = self.inner.slot.lock() {",
            "let _turn = self.turn.lock();",
            "let held = self.turn.lock().await; let other = self.other.lock();",
        ] {
            assert!(locks_by_hand(by_hand), "{by_hand}");
        }
        for through in [
            "let held = lock(&self.state);",
            "let held = self.turn.lock().await;",
            "let mut state = self.lock();",
            "if self.turn.try_lock().is_ok() {",
        ] {
            assert!(!locks_by_hand(through), "{through}");
        }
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

    /// A run asked for while its key runs answers with that run; a cancelled run leaves nothing
    /// for the next to join.
    #[tokio::test]
    async fn a_second_run_joins_the_first() {
        let flight = SingleFlight::<u32>::default();
        let (release, wait) = tokio::sync::oneshot::channel::<()>();
        let first = flight.run(
            "a",
            async {
                let _ = wait.await;
                1
            },
            || 0,
        );
        let second = flight.run("a", async { 2 }, || 0);
        let (first, second) = tokio::join!(first, async {
            tokio::task::yield_now().await;
            let _ = release.send(());
            second.await
        });
        assert_eq!((first, second), (1, 1));
        assert!(flight.running().is_empty());
        let cancelled = flight.run("b", std::future::pending::<u32>(), || 0);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), cancelled)
                .await
                .is_err()
        );
        assert_eq!(flight.run("b", async { 3 }, || 0).await, 3);
    }

    /// A forgotten key's next run starts afresh while the first still runs, and the first one
    /// ending leaves the new run in place for later runs to join.
    #[tokio::test]
    async fn a_forgotten_key_runs_afresh() {
        let flight = Arc::new(SingleFlight::<u32>::default());
        let start = |value: u32| {
            let (release, wait) = tokio::sync::oneshot::channel::<()>();
            let flight = Arc::clone(&flight);
            let run = tokio::spawn(async move {
                let work = async move {
                    let _ = wait.await;
                    value
                };
                flight.run("a", work, || 0).await
            });
            (release, run)
        };
        let (release_first, first) = start(1);
        tokio::task::yield_now().await;
        assert_eq!(flight.running(), ["a"]);
        flight.forget("a");
        assert!(flight.running().is_empty());
        let (release_second, second) = start(2);
        tokio::task::yield_now().await;
        let _ = release_first.send(());
        assert_eq!(first.await.unwrap(), 1);
        assert_eq!(flight.running(), ["a"]);
        let (_, third) = start(3);
        tokio::task::yield_now().await;
        let _ = release_second.send(());
        assert_eq!((second.await.unwrap(), third.await.unwrap()), (2, 2));
    }

    /// Runs of one key asked for at the same moment on different threads start it once: the
    /// key was looked up under one lock and added under another, so two callers could both find
    /// none and both run (two syncs of one account downloading its games twice).
    #[test]
    fn runs_asked_for_at_once_start_once() {
        const CALLERS: usize = 8;
        for _ in 0..200 {
            let flight = Arc::new(SingleFlight::<u32>::default());
            let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (release, released) = tokio::sync::watch::channel(false);
            // The callers start together; then, once each has been polled (joined or started),
            // the run is released.
            let (together, polled) = (
                Arc::new(std::sync::Barrier::new(CALLERS)),
                Arc::new(std::sync::Barrier::new(CALLERS + 1)),
            );
            let callers: Vec<_> = (0..CALLERS)
                .map(|_| {
                    let (flight, started) = (Arc::clone(&flight), Arc::clone(&started));
                    let (together, polled) = (Arc::clone(&together), Arc::clone(&polled));
                    let mut released = released.clone();
                    std::thread::spawn(move || {
                        let work = async move {
                            started.fetch_add(1, Ordering::SeqCst);
                            let _ = released.wait_for(|go| *go).await;
                            1
                        };
                        together.wait();
                        let mut call = std::pin::pin!(flight.run("a", work, || 0));
                        let mut context = Context::from_waker(Waker::noop());
                        let first = call.as_mut().poll(&mut context);
                        polled.wait();
                        match first {
                            Poll::Ready(value) => value,
                            Poll::Pending => tokio::runtime::Builder::new_current_thread()
                                .build()
                                .expect("runtime")
                                .block_on(call),
                        }
                    })
                })
                .collect();
            polled.wait();
            let _ = release.send(true);
            for caller in callers {
                assert_eq!(caller.join().expect("caller"), 1);
            }
            assert_eq!(started.load(Ordering::SeqCst), 1, "the run started twice");
        }
    }

    #[tokio::test]
    async fn a_panic_becomes_an_error() {
        assert_eq!(caught(async { 7 }).await, Ok(7));
        assert_eq!(
            caught(async { panic!("boom") }).await,
            Err::<(), _>(Panicked)
        );
    }

    #[tokio::test]
    async fn detached_work_reports_its_panic() {
        let reported = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&reported);
        spawn_guarded(async { panic!("boom") }, move || {
            flag.store(true, Ordering::SeqCst)
        })
        .await
        .unwrap();
        assert!(reported.load(Ordering::SeqCst));
        let quiet = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&quiet);
        spawn_guarded(async {}, move || flag.store(true, Ordering::SeqCst))
            .await
            .unwrap();
        assert!(!quiet.load(Ordering::SeqCst));
    }
}
