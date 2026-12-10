//! UCI engine processes. A controller owns the process, its pipes,
//! every deadline, termination and the option cache; consumers own positions and the meaning of
//! `info` lines. Cancellation flows through `CancellationToken`s. Dropping a controller
//! terminates its process; a dropped future never leaves a search running unobserved.
//!
//! Engine registries (maintenance, closing every engine) live in an `EngineHub`, so independent
//! cores and parallel tests do not share one another's engines.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::future::join_all;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, Result};

/// The constructor's default deadline for the handshake and `isready`.
#[doc(hidden)]
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(10);
/// How long a search may take to acknowledge `stop` before the engine is failed.
const STOP_DEADLINE: Duration = Duration::from_secs(2);
/// After a termination request, the process is killed if it has not exited by then.
const TERMINATION_DEADLINE: Duration = Duration::from_secs(1);
/// How long maintenance and shutdown wait for engines to exit.
pub(crate) const EXIT_DEADLINE: Duration = Duration::from_secs(4);
/// Engines that outlived `EXIT_DEADLINE` during a replacement.
pub(crate) const EXIT_TIMEOUT_MESSAGE: kchess_contracts::said::Said =
    kchess_contracts::said::STOCKFISH_DID_NOT_EXIT_THE_PREVIOUS_ENGINE;
/// The longest output line an engine may write; a longer one fails the engine.
const LINE_LIMIT: u64 = 1_000_000;
/// Bytes of stderr kept for failure diagnostics.
const STDERR_LIMIT: usize = 2048;

type Matcher = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type OnLine = Box<dyn FnMut(&str) + Send>;
type LineSink = Arc<Mutex<OnLine>>;

/// The search was stopped on purpose.
#[doc(hidden)]
pub fn search_cancelled() -> CoreError {
    CoreError::aborted(kchess_contracts::said::ENGINE_SEARCH_CANCELLED)
}

use crate::tasks::lock;

/// Resolves when `cancel` fires; never resolves without a token.
pub(crate) async fn cancelled_or_pending(cancel: Option<&CancellationToken>) {
    match cancel {
        Some(token) => token.cancelled().await,
        None => std::future::pending().await,
    }
}

fn stopped_unexpectedly() -> CoreError {
    CoreError::new(kchess_contracts::said::STOCKFISH_STOPPED_UNEXPECTEDLY_CHOOSE_ANOTHER_ENGINE_OR)
}

/// Owns the engines this core started, so maintenance and shutdown can reach them.
pub struct EngineHub {
    host: Arc<dyn Host>,
    exit_deadline: Duration,
    maintenance: Arc<AtomicBool>,
    controllers: Mutex<Vec<Weak<Inner>>>,
}

/// Holds the maintenance flag: no engine may start while it lives. Dropping it clears the flag
/// on every exit path.
pub struct MaintenanceHold(Arc<AtomicBool>);

impl Drop for MaintenanceHold {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl EngineHub {
    pub fn new(host: Arc<dyn Host>) -> EngineHub {
        EngineHub {
            host,
            exit_deadline: EXIT_DEADLINE,
            maintenance: Arc::new(AtomicBool::new(false)),
            controllers: Mutex::new(Vec::new()),
        }
    }

    /// Refuses new engines, runs `stop_owners`, and waits
    /// for every engine to exit. The returned hold keeps engines refused until it is dropped.
    #[doc(hidden)]
    pub async fn suspend(&self, stop_owners: impl FnOnce()) -> Result<MaintenanceHold> {
        self.assert_available()?;
        self.maintenance.store(true, Ordering::SeqCst);
        let hold = MaintenanceHold(Arc::clone(&self.maintenance));
        stop_owners();
        self.close_all(EXIT_TIMEOUT_MESSAGE).await?;
        Ok(hold)
    }

    /// Replaces the 4 s exit deadline; tests use it to reach the retained-executable path quickly.
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn with_exit_deadline(mut self, deadline: Duration) -> EngineHub {
        self.exit_deadline = deadline;
        self
    }

    /// Refuses new engines while an executable is being replaced.
    #[doc(hidden)]
    pub fn assert_available(&self) -> Result<()> {
        if self.maintenance.load(Ordering::SeqCst) {
            return Err(CoreError::new(
                kchess_contracts::said::STOCKFISH_IS_BEING_UPDATED_RETRY_SHORTLY,
            ));
        }
        Ok(())
    }

    /// Terminates every engine and waits for their exit.
    pub async fn close_engines(&self) -> Result<()> {
        self.close_all(kchess_contracts::said::STOCKFISH_DID_NOT_EXIT_DURING_SHUTDOWN)
            .await
    }

    async fn close_all(&self, message: kchess_contracts::said::Said) -> Result<()> {
        let exits = join_all(self.live().into_iter().map(|engine| async move {
            engine.close();
            engine.closed().await;
        }));
        tokio::time::timeout(self.exit_deadline, exits)
            .await
            .map(|_| ())
            .map_err(|_| CoreError::new(message))
    }

    fn register(&self, engine: &Arc<Inner>) {
        let mut list = lock(&self.controllers);
        list.retain(|weak| weak.upgrade().is_some_and(|live| !live.exited()));
        list.push(Arc::downgrade(engine));
    }

    fn live(&self) -> Vec<Arc<Inner>> {
        let mut list = lock(&self.controllers);
        list.retain(|weak| weak.upgrade().is_some_and(|live| !live.exited()));
        list.iter().filter_map(Weak::upgrade).collect()
    }
}

/// A running UCI process. Dropping it terminates the process.
#[doc(hidden)]
pub struct UciController {
    inner: Arc<Inner>,
}

impl UciController {
    /// Spawns `command` with piped stdio and starts the `uci`/`isready` handshake in the
    /// background; `ready` reports its outcome. Must be called inside a Tokio runtime.
    #[doc(hidden)]
    pub fn start(
        hub: &EngineHub,
        mut command: Command,
        deadline: Duration,
    ) -> Result<UciController> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = crate::process::spawn(&mut command).map_err(|error| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_START_THE_ENGINE, error)
        })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(CoreError::new(
                kchess_contracts::said::ENGINE_PIPES_ARE_UNAVAILABLE,
            ));
        };
        let (writes, write_queue) = mpsc::unbounded_channel();
        let (kill, kill_requests) = mpsc::unbounded_channel();
        let (exit_tx, _) = watch::channel(false);
        let (ready_tx, _) = watch::channel(None);
        let inner = Arc::new(Inner {
            host: Arc::clone(&hub.host),
            deadline,
            state: Mutex::new(State::default()),
            options: Mutex::new(HashMap::new()),
            stderr: Mutex::new(String::new()),
            next_id: AtomicU64::new(1),
            writes,
            kill,
            exit_tx,
            ready_tx,
        });
        hub.register(&inner);
        // A panicking pipe task fails the engine, so its waiters are answered and it is stopped.
        let guarded = |work: Pin<Box<dyn Future<Output = ()> + Send>>| {
            let inner = Arc::clone(&inner);
            crate::tasks::spawn_guarded(work, move || {
                inner.fail(CoreError::new(
                    kchess_contracts::said::THE_ENGINE_STOPPED_AFTER_AN_INTERNAL_ERROR,
                ));
            });
        };
        guarded(Box::pin(reap(Arc::clone(&inner), child, kill_requests)));
        guarded(Box::pin(write_commands(
            Arc::clone(&inner),
            stdin,
            write_queue,
        )));
        guarded(Box::pin(read_lines(Arc::clone(&inner), stdout)));
        guarded(Box::pin(read_stderr(Arc::clone(&inner), stderr)));
        guarded(Box::pin(initialize(Arc::clone(&inner))));
        Ok(UciController { inner })
    }

    /// Resolves once `uci` and `isready` have been answered, or fails with the startup error.
    #[doc(hidden)]
    pub async fn ready(&self) -> Result<()> {
        self.inner.ready().await
    }

    /// The error that failed this engine, if any.
    #[doc(hidden)]
    pub fn failed(&self) -> Option<CoreError> {
        self.inner.failure()
    }

    /// Queues one command line; it is written in order and never contains a line break.
    #[doc(hidden)]
    pub fn write(&self, command: &str) -> Result<()> {
        self.inner.write(command)
    }

    /// Sends `command` and waits for the first line matching `matches`. `on_line` sees every
    /// line while the wait lasts. A `timeout` that elapses fails the whole engine.
    #[doc(hidden)]
    pub async fn command(
        &self,
        command: &str,
        matches: impl Fn(&str) -> bool + Send + Sync + 'static,
        timeout: Option<Duration>,
        on_line: Option<OnLine>,
    ) -> Result<String> {
        self.inner.command(command, matches, timeout, on_line).await
    }

    /// Runs one search. Cancelling `cancel` sends `stop`; a search that does not acknowledge it
    /// within 2 s fails the engine. A cancelled search reports `search_cancelled()`.
    #[doc(hidden)]
    pub async fn search(
        &self,
        command: &str,
        on_line: impl FnMut(&str) + Send + 'static,
        timeout: Option<Duration>,
        cancel: Option<&CancellationToken>,
    ) -> Result<String> {
        self.inner.search(command, on_line, timeout, cancel).await
    }

    /// Fails the engine with `search_cancelled()`, terminates the process and forgets its options.
    pub fn close(&self) {
        self.inner.close();
    }

    /// Resolves when the process has exited.
    #[doc(hidden)]
    pub async fn closed(&self) {
        self.inner.closed().await;
    }

    /// Writes only options whose value changed since the last confirmed sync, then `isready`
    /// once when anything changed. Order follows `options`.
    #[doc(hidden)]
    pub async fn ensure_options(&self, options: &[(&str, &str)]) -> Result<()> {
        self.inner.ensure_options(options).await
    }
}

impl Drop for UciController {
    fn drop(&mut self) {
        self.inner.close();
    }
}

#[derive(Default)]
struct State {
    failure: Option<CoreError>,
    listeners: Vec<Waiter>,
    searching: bool,
    stop: Option<CancellationToken>,
}

struct Waiter {
    id: u64,
    matches: Matcher,
    on_line: Option<LineSink>,
    reply: Option<oneshot::Sender<Result<String>>>,
}

/// Shared by the controller handle and its background tasks. Tasks hold `Arc<Inner>`; the
/// public handle does not, so dropping the handle closes the engine.
struct Inner {
    host: Arc<dyn Host>,
    deadline: Duration,
    state: Mutex<State>,
    options: Mutex<HashMap<String, String>>,
    stderr: Mutex<String>,
    next_id: AtomicU64,
    writes: mpsc::UnboundedSender<String>,
    kill: mpsc::UnboundedSender<()>,
    exit_tx: watch::Sender<bool>,
    ready_tx: watch::Sender<Option<Result<()>>>,
}

/// Abandons a command's waiter when its future is dropped before the answer came. The waiter
/// stays in line with no one to tell: the command was sent, so its answer is still on the way,
/// and it must absorb that answer rather than let it answer the next command waiting for the
/// same line (a dropped `isready` once let its `readyok` confirm the next options change before
/// the engine had read it).
struct ListenerGuard<'a> {
    inner: &'a Inner,
    id: u64,
}

impl Drop for ListenerGuard<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.inner.state);
        if let Some(waiter) = state.listeners.iter_mut().find(|w| w.id == self.id) {
            waiter.reply = None;
            waiter.on_line = None;
        }
    }
}

/// Clears the searching flag and the stop token on every exit path. A search that did not
/// complete (its future dropped, or it failed) fails the engine: its `bestmove` is still on the
/// way and would answer the next search on this process, so the process is not reused.
struct SearchGuard<'a> {
    inner: &'a Inner,
    completed: bool,
}

impl Drop for SearchGuard<'_> {
    fn drop(&mut self) {
        if !self.completed {
            self.inner.fail(search_cancelled());
        }
        let mut state = lock(&self.inner.state);
        state.searching = false;
        state.stop = None;
    }
}

impl Inner {
    fn log(&self, level: Level, message: String) {
        self.host.log(level, "uci", &message);
    }

    fn failure(&self) -> Option<CoreError> {
        lock(&self.state).failure.clone()
    }

    fn exited(&self) -> bool {
        *self.exit_tx.borrow()
    }

    async fn closed(&self) {
        let mut rx = self.exit_tx.subscribe();
        let _ = rx.wait_for(|done| *done).await;
    }

    async fn ready(&self) -> Result<()> {
        let mut rx = self.ready_tx.subscribe();
        let _ = rx.wait_for(Option::is_some).await;
        let value: Option<Result<()>> = rx.borrow().clone();
        value.unwrap_or_else(|| Err(stopped_unexpectedly()))
    }

    fn write(&self, command: &str) -> Result<()> {
        if let Some(error) = self.failure() {
            return Err(error);
        }
        if command.contains(['\r', '\n']) {
            return Err(CoreError::new(
                kchess_contracts::said::INVALID_ENGINE_COMMAND,
            ));
        }
        self.writes
            .send(format!("{command}\n"))
            .map_err(|_| self.failure().unwrap_or_else(stopped_unexpectedly))
    }

    async fn sync(&self) -> Result<String> {
        self.command(
            "isready",
            |line| line == "readyok",
            Some(self.deadline),
            None,
        )
        .await
    }

    async fn command(
        &self,
        command: &str,
        matches: impl Fn(&str) -> bool + Send + Sync + 'static,
        timeout: Option<Duration>,
        on_line: Option<OnLine>,
    ) -> Result<String> {
        let limit = timeout.filter(|duration| !duration.is_zero());
        let (reply, mut waiting) = oneshot::channel();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        {
            let mut state = lock(&self.state);
            if let Some(error) = &state.failure {
                return Err(error.clone());
            }
            state.listeners.push(Waiter {
                id,
                matches: Arc::new(matches),
                on_line: on_line.map(|callback| Arc::new(Mutex::new(callback))),
                reply: Some(reply),
            });
        }
        let _listener = ListenerGuard { inner: self, id };
        if let Err(error) = self.write(command) {
            self.log(
                Level::Warn,
                format!(
                    "Engine command write failed: {} {}",
                    uci_command_name(command),
                    error_summary(&error)
                ),
            );
            self.fail(error.clone());
            return Err(error);
        }
        let received = match limit {
            None => (&mut waiting).await,
            Some(limit) => match tokio::time::timeout(limit, &mut waiting).await {
                Ok(received) => received,
                Err(_elapsed) => {
                    self.log(
                        Level::Warn,
                        format!(
                            "Engine command timed out: {} timeoutMs={}",
                            uci_command_name(command),
                            limit.as_millis()
                        ),
                    );
                    self.fail(CoreError::new(
                        kchess_contracts::said::STOCKFISH_TIMED_OUT_RETRY_OR_CHOOSE_ANOTHER,
                    ));
                    (&mut waiting).await
                }
            },
        };
        match received {
            Ok(result) => result,
            Err(_) => Err(self.failure().unwrap_or_else(stopped_unexpectedly)),
        }
    }

    async fn search(
        &self,
        command: &str,
        on_line: impl FnMut(&str) + Send + 'static,
        timeout: Option<Duration>,
        cancel: Option<&CancellationToken>,
    ) -> Result<String> {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(crate::tasks::aborted());
        }
        let stop = CancellationToken::new();
        {
            let mut state = lock(&self.state);
            if state.searching {
                return Err(CoreError::new(
                    kchess_contracts::said::AN_ENGINE_SEARCH_IS_ALREADY_ACTIVE,
                ));
            }
            state.searching = true;
            state.stop = Some(stop.clone());
        }
        let mut _searching = SearchGuard {
            inner: self,
            completed: false,
        };
        let search = self.command(
            command,
            |line| line.starts_with("bestmove ") || line.starts_with("Nodes searched"),
            timeout,
            Some(Box::new(on_line) as OnLine),
        );
        tokio::pin!(search);
        let mut cancelled = false;
        let mut stop_at: Option<Instant> = None;
        let result = loop {
            tokio::select! {
                result = &mut search => break result,
                _ = stop.cancelled(), if !cancelled => {
                    cancelled = true;
                    if let Err(cause) = self.write("stop") {
                        self.log(Level::Debug, format!("Engine stop failed: {}", error_summary(&cause)));
                    }
                    stop_at = Some(Instant::now() + STOP_DEADLINE);
                }
                // Guarded on the search's own stop, not the caller's token: a token cancelled
                // just before the first poll must still stop the search.
                _ = cancelled_or_pending(cancel), if cancel.is_some() && !stop.is_cancelled() => {
                    stop.cancel();
                }
                _ = sleep_until(stop_at.unwrap_or_else(Instant::now)), if stop_at.is_some() => {
                    stop_at = None;
                    self.fail(CoreError::new(kchess_contracts::said::STOCKFISH_DID_NOT_STOP_RETRY_THE_SEARCH));
                }
            }
        };
        let line = result?;
        // The search completed (even if cancelled): do not send a second `stop` on drop.
        // A cancelled search already sent `stop` above; a completed one needs none.
        _searching.completed = true;
        // Cancelled as the engine finished: its last lines were dropped as cancelled, so the
        // search is not complete either. The finished reply could win the race with the stop,
        // and a stopped analysis was published (and kept) as completed.
        if cancelled || stop.is_cancelled() || cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(search_cancelled());
        }
        Ok(line)
    }

    fn close(&self) {
        self.fail(search_cancelled());
        self.clear_engine_options();
    }

    fn clear_engine_options(&self) {
        lock(&self.options).clear();
    }

    async fn ensure_options(&self, options: &[(&str, &str)]) -> Result<()> {
        let pending: Vec<(&str, &str)> = {
            let known = lock(&self.options);
            options
                .iter()
                .filter(|(name, value)| known.get(*name).map(String::as_str) != Some(*value))
                .copied()
                .collect()
        };
        if pending.is_empty() {
            return Ok(());
        }
        {
            // Once sent, the engine may hold the new values even if this wait is dropped (a client
            // that leaves mid-search): forget the old ones now, recorded again once acknowledged,
            // so the next search sends them instead of trusting a stale cache.
            let mut known = lock(&self.options);
            for (name, _) in &pending {
                known.remove(*name);
            }
        }
        for (name, value) in &pending {
            self.write(&format!("setoption name {name} value {value}"))?;
        }
        if let Err(cause) = self.sync().await {
            // A failed engine is recreated; its replacement must configure from scratch.
            self.clear_engine_options();
            return Err(cause);
        }
        let mut known = lock(&self.options);
        for (name, value) in pending {
            known.insert(name.to_string(), value.to_string());
        }
        Ok(())
    }

    /// Records a failure once: waiters get the error and the process is terminated (the reaper
    /// escalates to a kill after `TERMINATION_DEADLINE`).
    fn fail(&self, error: CoreError) {
        let waiters = {
            let mut state = lock(&self.state);
            if state.failure.is_some() {
                drop(state);
                self.log(
                    Level::Debug,
                    format!("Engine failure already reported: {}", error_summary(&error)),
                );
                return;
            }
            state.failure = Some(error.clone());
            std::mem::take(&mut state.listeners)
        };
        if error.aborted {
            self.log(
                Level::Debug,
                format!("Engine stopped: {}", error_summary(&error)),
            );
        } else {
            self.log(
                Level::Warn,
                format!("Engine failed: {}", error_summary(&error)),
            );
        }
        for mut waiter in waiters {
            if let Some(reply) = waiter.reply.take() {
                let _ = reply.send(Err(error.clone()));
            }
        }
        // The reaper is already gone when the process exited on its own; nothing to kill then.
        let _ = self.kill.send(());
    }

    /// Hands one stdout line to every listener: `on_line` first, then the match. Callbacks run
    /// without the state lock, so they may call back into the controller.
    fn dispatch(&self, line: &str) {
        let listeners: Vec<(u64, Matcher, Option<LineSink>)> = lock(&self.state)
            .listeners
            .iter()
            .map(|waiter| {
                (
                    waiter.id,
                    Arc::clone(&waiter.matches),
                    waiter.on_line.clone(),
                )
            })
            .collect();
        if listeners.is_empty() {
            return;
        }
        // The engine answers commands in the order they were sent, so a line answers only the
        // oldest waiter it matches: two `isready`s get one `readyok` each.
        let mut matched = None;
        for (id, matches, sink) in &listeners {
            if let Some(sink) = sink {
                let mut callback = lock(sink);
                let callback: &mut OnLine = &mut callback;
                callback(line);
            }
            if matched.is_none() && matches(line) {
                matched = Some(*id);
            }
        }
        let Some(id) = matched else {
            return;
        };
        let mut state = lock(&self.state);
        // A listener the engine's failure answered meanwhile is gone; an abandoned one is
        // removed with no one to tell.
        if let Some(at) = state.listeners.iter().position(|waiter| waiter.id == id) {
            let mut waiter = state.listeners.remove(at);
            if let Some(reply) = waiter.reply.take() {
                let _ = reply.send(Ok(line.to_string()));
            }
        }
    }
}

async fn initialize(inner: Arc<Inner>) {
    let result: Result<()> = async {
        inner
            .command("uci", |line| line == "uciok", Some(inner.deadline), None)
            .await?;
        inner.sync().await?;
        Ok(())
    }
    .await;
    if let Err(error) = &result {
        inner.log(
            Level::Debug,
            format!("Engine init deferred: {}", error_summary(error)),
        );
    }
    inner.ready_tx.send_replace(Some(result));
}

async fn write_commands(
    inner: Arc<Inner>,
    mut stdin: ChildStdin,
    mut queue: mpsc::UnboundedReceiver<String>,
) {
    let mut exited = inner.exit_tx.subscribe();
    // `borrow` before the loop: an exit that already happened is seen, not awaited.
    let done = *exited.borrow();
    if done {
        return;
    }
    loop {
        tokio::select! {
            line = queue.recv() => {
                let Some(line) = line else { break };
                if let Err(error) = stdin.write_all(line.as_bytes()).await {
                    inner.fail(CoreError::caused_by(kchess_contracts::said::COULD_NOT_SEND_A_COMMAND_TO_THE, error));
                    break;
                }
            }
            _ = exited.changed() => break,
        }
    }
}

async fn read_lines(inner: Arc<Inner>, stdout: ChildStdout) {
    let mut reader = BufReader::new(stdout);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match (&mut reader)
            .take(LINE_LIMIT)
            .read_until(b'\n', &mut buffer)
            .await
        {
            Ok(0) => break,
            Ok(read) if cut_off(read, &buffer) => {
                inner.fail(CoreError::new(
                    kchess_contracts::said::INVALID_ENGINE_OUTPUT,
                ));
                return;
            }
            Ok(_) => {
                let raw = String::from_utf8_lossy(&buffer);
                let line = raw.trim();
                if !line.is_empty() {
                    inner.dispatch(line);
                }
            }
            Err(error) => {
                inner.log(Level::Warn, format!("Engine output read failed: {error}"));
                break;
            }
        }
    }
    // The output ended. An engine that exits ends it first, and its exit says why; one still
    // running can answer nothing more, and a search waiting on it would wait forever.
    let mut exited = inner.exit_tx.subscribe();
    let exits = async {
        while !*exited.borrow_and_update() {
            if exited.changed().await.is_err() {
                break;
            }
        }
    };
    if tokio::time::timeout(STOP_DEADLINE, exits).await.is_err() {
        inner.fail(CoreError::new(
            kchess_contracts::said::THE_ENGINE_STOPPED_ANSWERING,
        ));
    }
}

/// Whether a read of `read` bytes into `line` stopped at `LINE_LIMIT` before the line ended.
fn cut_off(read: usize, line: &[u8]) -> bool {
    read as u64 == LINE_LIMIT && line.last() != Some(&b'\n')
}

async fn read_stderr(inner: Arc<Inner>, mut stderr: ChildStderr) {
    let mut chunk = [0u8; 512];
    loop {
        match stderr.read(&mut chunk).await {
            Ok(0) => break,
            Ok(read) => {
                let mut snippet = lock(&inner.stderr);
                if snippet.len() < STDERR_LIMIT {
                    let take = (STDERR_LIMIT - snippet.len()).min(read);
                    snippet.push_str(&String::from_utf8_lossy(&chunk[..take]));
                }
            }
            Err(error) => {
                inner.log(Level::Debug, format!("Engine stderr read failed: {error}"));
                break;
            }
        }
    }
}

/// Owns the child. Terminates it on request (SIGTERM, then SIGKILL after the deadline) and
/// records how it exited.
async fn reap(inner: Arc<Inner>, mut child: Child, mut kill: mpsc::UnboundedReceiver<()>) {
    let mut terminating = false;
    let mut kill_at: Option<Instant> = None;
    let status = loop {
        tokio::select! {
            status = child.wait() => break status,
            Some(()) = kill.recv(), if !terminating => {
                terminating = true;
                request_termination(&mut child);
                kill_at = Some(Instant::now() + TERMINATION_DEADLINE);
            }
            _ = sleep_until(kill_at.unwrap_or_else(Instant::now)), if kill_at.is_some() => {
                kill_at = None;
                let _ = child.start_kill();
            }
        }
    };
    inner.exit_tx.send_replace(true);
    let (code, signal) = match &status {
        Ok(status) => exit_fields(status),
        Err(_) => ("null".to_string(), "none".to_string()),
    };
    if inner.failure().is_some() {
        inner.log(
            Level::Debug,
            format!("Engine process exited: code={code} signal={signal}"),
        );
        return;
    }
    let stderr = lock(&inner.stderr).clone();
    let stderr = if stderr.is_empty() {
        "stderr=empty".to_string()
    } else {
        format!(
            "stderr={}",
            collapse_whitespace(&stderr)
                .chars()
                .take(200)
                .collect::<String>()
        )
    };
    inner.log(
        Level::Warn,
        format!("Engine process exited unexpectedly: code={code} signal={signal} {stderr}"),
    );
    inner.fail(stopped_unexpectedly());
}

#[cfg(unix)]
fn request_termination(child: &mut Child) {
    // The child has not been reaped (`wait` has not returned), so this pid still names it.
    if let Some(pid) = child
        .id()
        .and_then(|id| rustix::process::Pid::from_raw(id as i32))
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
}

#[cfg(not(unix))]
fn request_termination(child: &mut Child) {
    let _ = child.start_kill();
}

fn exit_fields(status: &ExitStatus) -> (String, String) {
    let code = status
        .code()
        .map_or_else(|| "null".to_string(), |code| code.to_string());
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status
            .signal()
            .map_or_else(|| "none".to_string(), |signal| signal.to_string())
    };
    #[cfg(not(unix))]
    let signal = {
        let _ = status;
        "none".to_string()
    };
    (code, signal)
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One line, at most `max` characters.
pub(crate) fn truncate_for_log(text: &str, max: usize) -> String {
    let single = collapse_whitespace(text);
    let count = single.chars().count();
    if count <= max {
        return single;
    }
    let head: String = single.chars().take(max).collect();
    format!("{head}…({} more chars)", count - max)
}

/// A `CoreError` for the log: the name and the message, bounded.
pub(crate) fn error_summary(error: &CoreError) -> String {
    let name = if error.aborted { "AbortError" } else { "Error" };
    truncate_for_log(&format!("{name}: {}", error.message), 300)
}

/// A UCI command for the log: the command word and the move count, never the position itself.
fn uci_command_name(command: &str) -> String {
    let head = command.split_whitespace().next().unwrap_or(command);
    let moves = if command.contains(" moves ") {
        let tail = command.split(" moves ").nth(1).unwrap_or("");
        let count = if tail.is_empty() {
            0
        } else {
            tail.split(' ').count()
        };
        format!(" moves({count})")
    } else {
        String::new()
    };
    truncate_for_log(&format!("{head}{moves}"), 40)
}
