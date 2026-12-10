use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::task::{Context, Poll, Waker};

use futures_util::FutureExt;

use kchess_contracts::error::CoreError;

pub const ABORTED: &str = "This operation was aborted";

pub fn aborted() -> CoreError {
    CoreError::aborted(ABORTED)
}

pub fn started<F>(work: F) -> impl Future<Output = F::Output> + Send + 'static + use<F>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let mut work = Box::pin(work);
    let first = tokio::task::unconstrained(work.as_mut())
        .poll_unpin(&mut Context::from_waker(Waker::noop()));
    async move {
        match first {
            Poll::Ready(output) => output,
            Poll::Pending => work.await,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panicked;

pub async fn caught<T>(work: impl Future<Output = T>) -> Result<T, Panicked> {
    AssertUnwindSafe(work)
        .catch_unwind()
        .await
        .map_err(|_| Panicked)
}

pub use kchess_host::lock;

pub struct KeyedLocks<K> {
    locks: std::sync::Mutex<std::collections::BTreeMap<K, std::sync::Weak<tokio::sync::Mutex<()>>>>,
}

impl<K: Ord> KeyedLocks<K> {
    pub const fn new() -> KeyedLocks<K> {
        KeyedLocks {
            locks: std::sync::Mutex::new(std::collections::BTreeMap::new()),
        }
    }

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

pub struct OnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(undo) = self.0.take() {
            undo();
        }
    }
}

pub fn on_drop<F: FnOnce()>(undo: F) -> OnDrop<F> {
    OnDrop(Some(undo))
}

#[derive(Clone, Default)]
pub struct Scope {
    inner: std::sync::Arc<ScopeInner>,
}

#[derive(Default)]
struct ScopeInner {
    tracker: tokio_util::task::TaskTracker,
    running: std::sync::Mutex<Vec<tokio::task::AbortHandle>>,
    closed: std::sync::atomic::AtomicBool,
}

tokio::task_local! {
    static SCOPE: Scope;
}

impl Scope {
    pub async fn run<F: Future>(&self, work: F) -> F::Output {
        SCOPE.scope(self.clone(), work).await
    }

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

    pub fn enter<T>(&self, work: impl FnOnce() -> T) -> T {
        SCOPE.sync_scope(self.clone(), work)
    }

    pub fn running(&self) -> usize {
        self.inner.tracker.len()
    }
}

pub fn spawn<F>(work: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match SCOPE.try_with(Scope::clone) {
        Ok(scope) => scope.spawn(work),
        Err(_) => tokio::spawn(work),
    }
}

pub fn spawn_on<F>(runtime: &tokio::runtime::Handle, work: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let _entered = runtime.enter();
    spawn(work)
}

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

type Answer<T> = tokio::sync::watch::Receiver<Option<T>>;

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
    pub async fn run(
        &self,
        key: &str,
        run: impl Future<Output = T>,
        cancelled: impl Fn() -> T,
    ) -> T {
        let generation = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (send, receive) = tokio::sync::watch::channel(None);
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

    pub fn forget(&self, key: &str) {
        lock(&self.runs).remove(key);
    }

    pub fn running(&self) -> Vec<String> {
        lock(&self.runs).keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn the_core_reaches_a_poisoned_lock_only_through_lock() {
        let found =
            crate::source_scan::lines_matching(&["tasks.rs"], |line| line.contains("PoisonError"));
        assert!(
            found.is_empty(),
            "a poisoned lock reached by hand: {found:#?}"
        );
        let found = crate::source_scan::chains_matching(&["tasks.rs"], |chain| {
            chain != "let mut db = match slot.lock() {" && locks_by_hand(chain)
        });
        assert!(found.is_empty(), "a lock taken by hand: {found:#?}");
    }

    fn locks_by_hand(chain: &str) -> bool {
        chain.match_indices(".lock()").any(|(at, _)| {
            !chain[at..].starts_with(".lock().await") && !chain[..at].ends_with("self")
        })
    }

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
