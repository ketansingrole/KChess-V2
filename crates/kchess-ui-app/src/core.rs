//! The core as the GPUI app holds it (`kchess_client::CoreHandle`): the profile's shared core
//! service (`docs/shared-core.md`), which every KChess window uses, or a core embedded in the app.
//! Either runs on a Tokio runtime; the UI awaits its answers through channels, and its events
//! reach views through `CoreEvents`, an entity they subscribe to. The app opens it and answers
//! its host requests (`apps/gpui/src/core.rs`).

use crate::log::ResultExt as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::{App, Entity, EventEmitter, Global, Subscription};
use kchess_client::CoreHandle;
use kchess_contracts::calls::CoreCall;
use kchess_contracts::types::ProfileArea;
use kchess_contracts::{CoreError, HostReply};

pub use kchess_client::ClientEvent;
pub use kchess_contracts::CoreEvent;

/// What views subscribe to for core events, and for `ClientEvent::Reconnected`.
pub struct CoreEvents;

impl EventEmitter<ClientEvent> for CoreEvents {}

/// The core and the runtime it runs on.
pub struct CoreBridge {
    runtime: tokio::runtime::Runtime,
    handle: CoreHandle,
    /// The calls sent and not yet answered to the app (`waiting`).
    waiting: Arc<AtomicUsize>,
    /// The events the core sent and the app has not yet been given: only while tests delay them
    /// (`deliver`).
    delivering: Arc<AtomicUsize>,
    /// The method whose answers are held back, and when they go (`hold`).
    #[cfg(any(test, feature = "test-support"))]
    held: Held,
    /// The seeded delays of answers and events (`jitter.rs`), when `KCHESS_TEST_JITTER` asks.
    #[cfg(any(test, feature = "test-support"))]
    jitter: Option<Arc<crate::jitter::Jitter>>,
    /// Ends the bridge's own work in tests (delays, held answers, delayed events) at `close`.
    #[cfg(any(test, feature = "test-support"))]
    closing: tokio_util::sync::CancellationToken,
    /// Ends the waits for the core's answers at `close` once the core may never give them: it
    /// did not close in time, or its answers did not arrive in time after it closed.
    #[cfg(any(test, feature = "test-support"))]
    abandoned: tokio_util::sync::CancellationToken,
    /// How long `close` gives the core, and then the answers it sent (`CLOSE_DEADLINE`).
    #[cfg(any(test, feature = "test-support"))]
    close_deadline: std::time::Duration,
    /// That work, which `close` waits for: a delay that outlived it woke a GPUI task after the
    /// test's executor was gone, on a core thread, and aborted the test binary.
    #[cfg(any(test, feature = "test-support"))]
    tasks: tokio_util::task::TaskTracker,
    /// Where the delayed events stand (`deliver`), which answers wait on.
    #[cfg(any(test, feature = "test-support"))]
    order: Arc<std::sync::OnceLock<Order<ClientEvent>>>,
    /// The test's scripted core, which answers every call in place of a core
    /// (`crate::scripted`).
    #[cfg(any(test, feature = "test-support"))]
    script: Option<crate::scripted::Script>,
}

/// The method whose answers are held back, and the signal that releases them.
#[cfg(any(test, feature = "test-support"))]
type Held = Arc<std::sync::Mutex<Option<(&'static str, tokio::sync::watch::Receiver<bool>)>>>;

/// The held method, as a test that panicked while holding it left it.
#[cfg(any(test, feature = "test-support"))]
fn held(
    held: &Held,
) -> std::sync::MutexGuard<'_, Option<(&'static str, tokio::sync::watch::Receiver<bool>)>> {
    kchess_host::lock(held)
}

/// The answers `CoreBridge::hold` holds back: the core has answered, the app is not told until
/// `release` (or the drop).
#[cfg(any(test, feature = "test-support"))]
pub struct HeldAnswers {
    held: Held,
    release: tokio::sync::watch::Sender<bool>,
}

#[cfg(any(test, feature = "test-support"))]
impl HeldAnswers {
    /// Calls sent from now on are answered as usual; the ones held stay held.
    #[cfg(any(test, feature = "test-support"))]
    pub fn stop_holding(&self) {
        held(&self.held).take();
    }

    /// The calls held so far: a test waits for one the app sends only after another answer.
    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        let holding = usize::from(held(&self.held).is_some());
        self.release.receiver_count() - holding
    }

    /// The answers held reach the app.
    #[cfg(any(test, feature = "test-support"))]
    pub fn release(self) {}
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for HeldAnswers {
    fn drop(&mut self) {
        self.stop_holding();
        self.release.send_replace(true);
    }
}

/// One call counted in `CoreBridge::waiting` until its answer is taken or the call is dropped.
struct Waiting(Arc<AtomicUsize>);

impl Waiting {
    fn start(count: &Arc<AtomicUsize>) -> Waiting {
        count.fetch_add(1, Ordering::SeqCst);
        Waiting(Arc::clone(count))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl CoreBridge {
    /// The core behind `handle`, running on `runtime`.
    pub fn new(runtime: tokio::runtime::Runtime, handle: CoreHandle) -> CoreBridge {
        CoreBridge {
            runtime,
            handle,
            waiting: Arc::default(),
            delivering: Arc::default(),
            #[cfg(any(test, feature = "test-support"))]
            held: Arc::default(),
            #[cfg(any(test, feature = "test-support"))]
            jitter: crate::jitter::Jitter::from_switches(),
            #[cfg(any(test, feature = "test-support"))]
            closing: tokio_util::sync::CancellationToken::new(),
            #[cfg(any(test, feature = "test-support"))]
            abandoned: tokio_util::sync::CancellationToken::new(),
            #[cfg(any(test, feature = "test-support"))]
            close_deadline: CLOSE_DEADLINE,
            #[cfg(any(test, feature = "test-support"))]
            tasks: tokio_util::task::TaskTracker::new(),
            #[cfg(any(test, feature = "test-support"))]
            order: Arc::default(),
            #[cfg(any(test, feature = "test-support"))]
            script: None,
        }
    }

    /// A bridge to no core, whose calls `script` answers on the caller's executor
    /// (`crate::scripted::start`). Its runtime starts no thread.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn scripted(script: crate::scripted::Script) -> CoreBridge {
        #[allow(clippy::expect_used, reason = "tests only: a runtime with no thread")]
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime with no thread");
        CoreBridge {
            script: Some(script),
            jitter: None,
            ..CoreBridge::new(runtime, CoreHandle::detached())
        }
    }

    /// The core's events as the app receives them: as they come, or in tests each after the
    /// seeded delay `KCHESS_TEST_JITTER` asks for (`jitter.rs`), in their order, counted in
    /// `waiting` until delivered (apart from the calls, so a call's count is never one off for
    /// an event the core sent meanwhile).
    pub fn deliver(
        &self,
        events: tokio::sync::mpsc::UnboundedReceiver<ClientEvent>,
    ) -> tokio::sync::mpsc::UnboundedReceiver<ClientEvent> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(jitter) = self.jitter.clone() {
            let (delivered, order) = delayed(
                self.runtime.handle(),
                events,
                jitter,
                &self.delivering,
                (&self.closing, &self.tasks),
            );
            self.order.set(order).ok();
            return delivered;
        }
        events
    }

    /// For tests: the answers to `method`'s calls sent until `HeldAnswers::stop_holding` reach the
    /// app only once released, after answers to later calls. The core answers each call on its
    /// own threads, so an answer can come after a later call's on a loaded machine.
    #[cfg(any(test, feature = "test-support"))]
    pub fn hold(&self, method: &'static str) -> HeldAnswers {
        let (release, released) = tokio::sync::watch::channel(false);
        *held(&self.held) = Some((method, released));
        HeldAnswers {
            held: Arc::clone(&self.held),
            release,
        }
    }

    /// This app's connection on the core: `origin` of its own writes in `profile:changed`.
    #[doc(hidden)]
    pub fn connection(&self) -> u64 {
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            return crate::scripted::CONNECTION;
        }
        self.handle.connection()
    }

    /// Tells the shared core whether this app's window is focused: the window focused last
    /// raises system notifications.
    pub fn focus(&self, focused: bool) {
        self.handle.focus(focused);
    }

    /// Tells the core this app has no window open (it runs in the background): what it started,
    /// such as analysis, stops; its account's event stream stays open for challenges.
    pub fn suspend(&self) {
        self.handle.suspend();
    }

    /// Runs `work` on the core's runtime; the future resolves on any executor.
    fn spawn<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        work: W,
    ) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
        let waiting = Waiting::start(&self.waiting);
        // A call after `close` in tests is answered here: its answer, woken on a core thread,
        // could otherwise reach a test whose executor is gone.
        #[cfg(any(test, feature = "test-support"))]
        let closed = self.closing.is_cancelled();
        #[cfg(not(any(test, feature = "test-support")))]
        let closed = false;
        let answer = (!closed).then(|| self.run(work, false));
        async move {
            let _waiting = waiting;
            match answer {
                Some(answer) => answer.await,
                None => Err(stopped()),
            }
        }
    }

    /// `work` run on the core's runtime, and its answer; `abort`: dropped unanswered, the answer
    /// stops the work.
    #[cfg(not(any(test, feature = "test-support")))]
    fn run<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        work: W,
        abort: bool,
    ) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
        run_on(self.runtime.handle(), work, abort)
    }

    /// `run`, the answer late as `jittered` holds it back. It comes through a channel the delay
    /// fills before it ends: `close` waits for the delays (a `TaskTracker`), and a task's own
    /// output is stored only after its future is dropped, so an answer read from the task could
    /// still be pending once `close` returned (`close_ends_and_waits_for_the_delays`, Linux CI).
    #[cfg(any(test, feature = "test-support"))]
    fn run<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        work: W,
        abort: bool,
    ) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
        let (handed, answer) = tokio::sync::oneshot::channel();
        let delayed = self.jittered(work, handed);
        let task = self.runtime.spawn(delayed);
        let abort = abort.then(|| AbortOnDrop(task.abort_handle()));
        async move {
            let _abort = abort;
            answer.await.unwrap_or_else(|_| Err(stopped()))
        }
    }

    /// For tests: `answer`, then the next delay `KCHESS_TEST_JITTER` asks for (`jitter.rs`), and
    /// never before the events the core sent ahead of it: a check's own report, sent before its
    /// answer, never comes after it. It is handed over on `handed`; `close` ends and waits for it,
    /// and hands over `stopped` in place of an answer the core may never give.
    #[cfg(any(test, feature = "test-support"))]
    fn jittered<T: Send + 'static, F: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        answer: F,
        handed: tokio::sync::oneshot::Sender<Result<T, CoreError>>,
    ) -> impl Future<Output = ()> + Send + 'static + use<T, F> {
        let delay = self.jitter.as_ref().map(|jitter| jitter.answer());
        let (closing, abandoned) = (self.closing.clone(), self.abandoned.clone());
        let order = Arc::clone(&self.order);
        self.tasks.track_future(async move {
            let answer = abandoned
                .run_until_cancelled(answer)
                .await
                .unwrap_or_else(|| Err(stopped()));
            let sent = order.get().map(Order::sent);
            if let Some(delay) = delay {
                closing.run_until_cancelled(tokio::time::sleep(delay)).await;
            }
            if let (Some(order), Some(sent)) = (order.get(), sent) {
                closing.run_until_cancelled(order.delivered(sent)).await;
            }
            // Nobody may be waiting for it any more: a dropped call.
            handed.send(answer).ok();
        })
    }

    /// `request` for a lookup a newer one replaces: dropped before its answer, it cancels the
    /// call in the core rather than leaving it to run for nobody.
    pub(crate) fn lookup<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(script) = &self.script {
            return futures::future::Either::Left(self.scripted_answer(script, call));
        }
        let waiting = Waiting::start(&self.waiting);
        let answer = self.handle.request(call);
        #[cfg(any(test, feature = "test-support"))]
        let answer = self.held_back(C::METHOD, answer);
        let answer = self.run(answer, true);
        let answer = async move {
            let _waiting = waiting;
            answer.await
        };
        #[cfg(any(test, feature = "test-support"))]
        let answer = futures::future::Either::Right(answer);
        answer
    }

    /// The calls this app has sent the core and not yet had answered, and the core's events it
    /// has not yet been given (only while tests delay them): none while it waits on nothing. The
    /// end-to-end tests let real time pass for the core's threads only while some are
    /// (`Harness::settle`).
    #[doc(hidden)]
    pub fn waiting(&self) -> usize {
        self.calls() + self.delivering.load(Ordering::SeqCst)
    }

    /// The calls alone of `waiting`.
    fn calls(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }

    /// A typed core call (`kchess_contracts::calls`); the future resolves on any executor.
    pub fn request<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(script) = &self.script {
            return futures::future::Either::Left(self.scripted_answer(script, call));
        }
        let answer = self.handle.request(call);
        #[cfg(any(test, feature = "test-support"))]
        let answer = self.held_back(C::METHOD, answer);
        let answer = self.spawn(answer);
        #[cfg(any(test, feature = "test-support"))]
        let answer = futures::future::Either::Right(answer);
        answer
    }

    /// `script`'s answer to `call`, counted in `waiting` until taken.
    #[cfg(any(test, feature = "test-support"))]
    fn scripted_answer<C: CoreCall + Send + 'static>(
        &self,
        script: &crate::scripted::Script,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C>
    where
        C::Answer: Send,
    {
        let waiting = Waiting::start(&self.waiting);
        let answer = script.request(call);
        async move {
            let _waiting = waiting;
            answer.await
        }
    }

    /// `answer` to a call to `method`, held back while a test holds the answers to it
    /// (`CoreBridge::hold`).
    #[cfg(any(test, feature = "test-support"))]
    fn held_back<F: Future<Output: Send> + Send + 'static>(
        &self,
        method: &'static str,
        answer: F,
    ) -> impl Future<Output = F::Output> + Send + 'static + use<F> {
        let release = held(&self.held)
            .as_ref()
            .filter(|(holding, _)| *holding == method)
            .map(|(_, released)| released.clone());
        let closing = self.closing.clone();
        async move {
            let answer = answer.await;
            if let Some(mut release) = release {
                // The sender is dropped only after it released them; `close` ends the wait.
                closing
                    .run_until_cancelled(release.wait_for(|released| *released))
                    .await;
            }
            answer
        }
    }

    /// A typed core call waited for: only before the window opens, as the app needs its library
    /// and preferences before it draws.
    #[track_caller]
    pub fn request_now<C: CoreCall + Send + 'static>(&self, call: C) -> Result<C::Answer, CoreError>
    where
        C::Answer: Send,
    {
        crate::slow_calls::call("a core call waited for (AppCore::request_now)");
        let answer = self.request(call);
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            return futures::executor::block_on(answer);
        }
        self.runtime.block_on(answer)
    }

    /// The answer to the host request `id`.
    pub fn reply(
        &self,
        id: u64,
        reply: HostReply,
    ) -> impl Future<Output = Result<(), CoreError>> + use<> {
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            drop((id, reply));
            return futures::future::Either::Left(std::future::ready(Ok(())));
        }
        let answer = self.spawn(self.handle.reply(id, reply));
        #[cfg(any(test, feature = "test-support"))]
        let answer = futures::future::Either::Right(answer);
        answer
    }

    /// Done with the core: an embedded one cancels its work and releases the profile, waiting at
    /// most a few seconds; the shared core closes on its own once no window uses it.
    #[track_caller]
    pub(crate) fn close(&self) {
        crate::slow_calls::call("the core closing (AppCore::close)");
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            self.closing.cancel();
            return;
        }
        #[cfg(any(test, feature = "test-support"))]
        let deadline = self.close_deadline;
        #[cfg(not(any(test, feature = "test-support")))]
        let deadline = CLOSE_DEADLINE;
        let handle = self.handle.clone();
        let closing = self.runtime.spawn(async move { handle.close().await });
        let closed = self
            .runtime
            .block_on(async { tokio::time::timeout(deadline, closing).await })
            .map_err(|_| format!("The core did not close within {} s", deadline.as_secs()))
            .warn_on_err()
            .is_some();
        // The bridge's own work in tests ends, before the test's executor goes, whether or not
        // the core closed in time: inside the core's deadline, a core that overran it (on
        // Windows runners that ran the suite several times slower, 2026-12-03) left an answer
        // delayed by a minute pending once `close` returned
        // (`a_close_the_core_overran_still_hands_over_every_answer`).
        self.end_own_work(closed, deadline);
    }

    /// The app has no work of the bridge's own to end.
    #[cfg(not(any(test, feature = "test-support")))]
    fn end_own_work(&self, _closed: bool, _deadline: std::time::Duration) {}

    /// For tests: ends the bridge's delays and waits for them. The answers a closed core sent
    /// are still on their way, so they are waited for up to `deadline`; those of a core that did
    /// not close in time may never come, so they are not.
    #[cfg(any(test, feature = "test-support"))]
    fn end_own_work(&self, closed: bool, deadline: std::time::Duration) {
        self.closing.cancel();
        self.tasks.close();
        let ended = closed
            && self
                .runtime
                .block_on(async { tokio::time::timeout(deadline, self.tasks.wait()).await })
                .is_ok();
        if !ended {
            // Every wait of the bridge's own is cancellable now, so this one ends at once.
            self.abandoned.cancel();
            self.runtime.block_on(self.tasks.wait());
        }
    }
}

/// Where delayed events stand: how many the core has sent and how many reached the app.
#[cfg(any(test, feature = "test-support"))]
struct Order<E> {
    /// The core's events not yet taken for delaying.
    source: Arc<std::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<E>>>,
    /// The events taken for delaying.
    taken: Arc<std::sync::atomic::AtomicU64>,
    /// The events handed to the app.
    delivered: tokio::sync::watch::Receiver<u64>,
}

#[cfg(any(test, feature = "test-support"))]
impl<E> Order<E> {
    /// The events the core has sent so far, delivered or not.
    fn sent(&self) -> u64 {
        let source = kchess_host::lock(&self.source);
        self.taken.load(Ordering::SeqCst) + source.len() as u64
    }

    /// Once the app has been given `count` events.
    async fn delivered(&self, count: u64) {
        let mut delivered = self.delivered.clone();
        // Gone only once no event will come.
        delivered
            .wait_for(|delivered| *delivered >= count)
            .await
            .ok();
    }
}

/// `events`, each released `jitter`'s next delay after it came but never before the one ahead of
/// it, and counted in `waiting` until it is; with where they stand, for the answers to wait on.
/// Each one's time is set as it comes, so a burst of events is not delayed by the sum of their
/// delays. `closing` ends it, and `tasks` holds it for `close` to wait on.
#[cfg(any(test, feature = "test-support"))]
fn delayed<E: Send + 'static>(
    runtime: &tokio::runtime::Handle,
    events: tokio::sync::mpsc::UnboundedReceiver<E>,
    jitter: Arc<crate::jitter::Jitter>,
    waiting: &Arc<AtomicUsize>,
    (closing, tasks): (
        &tokio_util::sync::CancellationToken,
        &tokio_util::task::TaskTracker,
    ),
) -> (tokio::sync::mpsc::UnboundedReceiver<E>, Order<E>) {
    let (timed, mut due) = tokio::sync::mpsc::unbounded_channel();
    let (send, delivered) = tokio::sync::mpsc::unbounded_channel();
    let (handed, handed_count) = tokio::sync::watch::channel(0u64);
    let order = Order {
        source: Arc::new(std::sync::Mutex::new(events)),
        taken: Arc::default(),
        delivered: handed_count,
    };
    let (source, taken) = (Arc::clone(&order.source), Arc::clone(&order.taken));
    let waiting = Arc::clone(waiting);
    let ended = closing.clone();
    let closing = closing.clone();
    tasks.spawn_on(
        async move {
            // Taken and counted under the lock `Order::sent` reads them under.
            let next = || {
                std::future::poll_fn(|cx| {
                    let mut source = kchess_host::lock(&source);
                    source.poll_recv(cx).map(|event| {
                        event.map(|event| (event, taken.fetch_add(1, Ordering::SeqCst) + 1))
                    })
                })
            };
            let mut last = tokio::time::Instant::now();
            while let Some(Some((event, number))) = closing.run_until_cancelled(next()).await {
                last = last.max(tokio::time::Instant::now() + jitter.event());
                let counted = Waiting::start(&waiting);
                if timed.send((event, number, last, counted)).is_err() {
                    break;
                }
            }
        },
        runtime,
    );
    let closing = ended;
    tasks.spawn_on(
        async move {
            while let Some(Some((event, number, at, _waiting))) =
                closing.run_until_cancelled(due.recv()).await
            {
                let slept = closing.run_until_cancelled(tokio::time::sleep_until(at));
                if slept.await.is_none() || send.send(event).is_err() {
                    break;
                }
                handed.send_replace(number);
            }
        },
        runtime,
    );
    (delivered, order)
}

/// How long `close` waits for an embedded core to close.
const CLOSE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

fn stopped() -> CoreError {
    CoreError::new("The KChess core stopped")
}

/// Stops a task when dropped.
struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs `work` on `runtime`; the future resolves on any executor, and with `abort`, dropped
/// first it aborts the work, which drops the core call with it.
#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
fn run_on<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
    runtime: &tokio::runtime::Handle,
    work: W,
    abort: bool,
) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
    let task = runtime.spawn(work);
    let abort = abort.then(|| AbortOnDrop(task.abort_handle()));
    async move {
        let _abort = abort;
        task.await.unwrap_or_else(|_| Err(stopped()))
    }
}

/// Orders a surface's reads of the profile : only the newest
/// read is shown, and one started before a local change is read again rather than shown over it.
#[derive(Default)]
pub(crate) struct Reads {
    latest: u64,
    edits: u64,
}

/// A read in flight: which one it was, and the local changes made before it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Read {
    id: u64,
    edits: u64,
}

/// The local changes made by some moment: a change whose answer carries the data too (a sync's)
/// was sent then, and a change shown since makes that answer out of date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edits(u64);

/// What to do with a read's answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Show,
    /// A newer read was started: drop this one.
    Superseded,
    /// A local change came after the read started: read again.
    Again,
}

impl Reads {
    pub(crate) fn start(&mut self) -> Read {
        self.latest += 1;
        Read {
            id: self.latest,
            edits: self.edits,
        }
    }

    /// A local change was made (sent to the core, or shown before it is).
    pub(crate) fn edited(&mut self) {
        self.edits += 1;
    }

    /// The local changes so far, for `edited_since`. Unlike `start`, it leaves the reads in
    /// flight current.
    pub(crate) fn edits(&self) -> Edits {
        Edits(self.edits)
    }

    /// Whether a local change was made since `before`.
    pub(crate) fn edited_since(&self, before: Edits) -> bool {
        self.edits != before.0
    }

    pub(crate) fn answer(&self, read: Read) -> Answer {
        if read.id != self.latest {
            Answer::Superseded
        } else if read.edits != self.edits {
            Answer::Again
        } else {
            Answer::Show
        }
    }
}

/// Runs `reload` when another window changes one of `areas` of the profile (`profile:changed`,
/// `docs/shared-core.md`), and after reconnecting to the core, which did not report what changed
/// meanwhile; this app's own writes are ignored. For as long as the app runs; a page keeps
/// `profile_changes` with its other subscriptions.
pub(crate) fn on_profile_change(
    cx: &mut App,
    areas: &'static [ProfileArea],
    reload: impl Fn(&mut App) + 'static,
) {
    profile_changes(cx, areas, reload).detach();
}

/// `on_profile_change` while the subscription is kept.
pub fn profile_changes(
    cx: &mut App,
    areas: &'static [ProfileArea],
    reload: impl Fn(&mut App) + 'static,
) -> Subscription {
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| {
        let change = match event {
            ClientEvent::Reconnected => return reload(cx),
            ClientEvent::Event(CoreEvent::ProfileChanged(change)) => change,
            _ => return,
        };
        if change.origin == cx.global::<AppCore>().bridge.connection() {
            return;
        }
        if change.areas.iter().any(|area| areas.contains(area)) {
            reload(cx);
        }
    })
}

/// Which connection raises system notifications now (`alerts:owner`); `None` until the core says.
#[derive(Default)]
pub struct AlertsOwnerGlobal(pub Option<u64>);

impl Global for AlertsOwnerGlobal {}

/// Whether this app may raise a system notification: it is the alert owner, or nobody is.
pub fn alerts_here(cx: &App) -> bool {
    let own = cx.global::<AppCore>().bridge.connection();
    cx.try_global::<AlertsOwnerGlobal>()
        .and_then(|owner| owner.0)
        .is_none_or(|owner| owner == own)
}

/// The local stand-in for Lichess an automated run started the core with
/// (`TestSwitches::lichess_origin`): the app's own requests of Lichess, its pictures, go there too.
pub struct TestLichessOrigin(pub String);

impl Global for TestLichessOrigin {}

/// The app's core, reachable from any view: `cx.global::<AppCore>()`.
#[derive(Clone)]
pub struct AppCore {
    pub bridge: Arc<CoreBridge>,
    pub events: Entity<CoreEvents>,
}

impl Global for AppCore {}

impl AppCore {
    /// Run a typed core call (`kchess_contracts::calls`): its method with its arguments, and its
    /// answer read in its shape.
    pub fn request<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        self.bridge.request(call)
    }

    /// `request` for a lookup a newer one replaces (`CoreBridge::lookup`).
    pub fn lookup<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        self.bridge.lookup(call)
    }
}

/// The folder the profile's shared core service runs from: one copy of this release's service,
/// outside the app so an update can replace the app while it runs (`docs/shared-core.md`).
pub fn service_folder() -> Option<std::path::PathBuf> {
    kchess_client::discovery::runtime_dir()
}

#[cfg(test)]
mod tests {
    /// Delayed events still arrive in the order the core sent them, and are waited on until
    /// they do: an event overtaking another would be a race the core never causes.
    #[test]
    fn delayed_events_keep_their_order() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let waiting = std::sync::Arc::default();
        let (send, events) = tokio::sync::mpsc::unbounded_channel();
        let jitter = std::sync::Arc::new(crate::jitter::Jitter::new(5, 3));
        let (closing, tasks) = Default::default();
        let (mut delivered, _) = super::delayed(
            runtime.handle(),
            events,
            jitter,
            &waiting,
            (&closing, &tasks),
        );
        for event in 0..40 {
            send.send(event).unwrap();
        }
        drop(send);
        let received = runtime.block_on(async {
            let mut received = Vec::new();
            while let Some(event) = delivered.recv().await {
                received.push(event);
            }
            received
        });
        assert_eq!(received, (0..40).collect::<Vec<_>>());
        assert_eq!(waiting.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    use super::{Answer, Reads};
    use kchess_contracts::types::ProfileArea;

    /// Closing an embedded core ends it: what is asked of it afterwards fails.
    #[gpui_kit::test]
    fn a_closed_core_answers_nothing_more(cx: &mut gpui_kit::TestAppContext) {
        let _core = cx.update(crate::tests::start_core);
        let core = cx.read(|cx| cx.global::<super::AppCore>().clone());
        assert!(
            core.bridge
                .request_now(kchess_contracts::calls::Usage {})
                .is_ok()
        );
        core.bridge.close();
        assert!(
            core.bridge
                .request_now(kchess_contracts::calls::Usage {})
                .is_err()
        );
    }

    /// An answer waits for the events the core sent before it, delivered or not yet taken for
    /// delaying: delayed apart, a check's answer came before the check's own report, and the
    /// late report undid a seek made in between (`KCHESS_TEST_JITTER=20`,
    /// `SEED=12227702194085158620`).
    #[test]
    fn an_answer_waits_for_the_events_sent_before_it() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let waiting = std::sync::Arc::default();
        let (send, events) = tokio::sync::mpsc::unbounded_channel();
        let jitter = std::sync::Arc::new(crate::jitter::Jitter::new(20, 5));
        let (closing, tasks) = Default::default();
        let (mut delivered, order) = super::delayed(
            runtime.handle(),
            events,
            jitter,
            &waiting,
            (&closing, &tasks),
        );
        send.send(1).unwrap();
        send.send(2).unwrap();
        let sent = order.sent();
        assert_eq!(sent, 2);
        runtime.block_on(order.delivered(sent));
        assert_eq!(delivered.try_recv(), Ok(1));
        assert_eq!(delivered.try_recv(), Ok(2));
    }

    /// Closing ends the delays the bridge holds answers back by, and waits for them: a delay
    /// that outlived it woke a GPUI task after the test's executor had gone, on a core thread,
    /// which aborted the whole test binary ("local task dropped by a thread that didn't spawn
    /// it").
    #[test]
    fn close_ends_and_waits_for_the_delays() {
        use futures::FutureExt as _;
        let (_profile, mut bridge, _events) = crate::tests::embedded(None);
        // Up to a minute: longer than any test waits.
        bridge.jitter = Some(std::sync::Arc::new(crate::jitter::Jitter::new(60_000, 1)));
        let answer = bridge.request(kchess_contracts::calls::Usage {});
        bridge.close();
        assert!(bridge.tasks.is_empty());
        assert!(answer.now_or_never().is_some());
        // A call after close is answered at once, never from a core thread later.
        let late = bridge.request(kchess_contracts::calls::Usage {});
        assert!(late.now_or_never().is_some_and(|answer| answer.is_err()));
    }

    /// Every answer a close waited for is ready once it returns, however the threads ran. Its
    /// answer was the delayed task's output, stored only after the delay's tracker let `close`
    /// go: with ten of these at once on this Mac, six processes found one still pending, and
    /// `close_ends_and_waits_for_the_delays` failed on Linux CI.
    #[test]
    fn every_answer_a_close_waited_for_is_ready() {
        use futures::FutureExt as _;
        let mut failed = 0;
        for _ in 0..400 {
            let (_profile, mut bridge, _events) = crate::tests::embedded(None);
            bridge.jitter = Some(std::sync::Arc::new(crate::jitter::Jitter::new(60_000, 1)));
            let answer = bridge.request(kchess_contracts::calls::Usage {});
            bridge.close();
            if answer.now_or_never().is_none() {
                failed += 1;
            }
        }
        assert_eq!(failed, 0, "of 400");
    }

    /// A close hands over every answer it waited for when the core takes longer than its
    /// deadline, or never answers at all. The bridge's own cleanup ran inside the core's deadline:
    /// a core that overran it on a Windows runner running this suite several times slower left
    /// an answer delayed by a minute, still pending once `close` returned
    /// (`every_answer_a_close_waited_for_is_ready`, CI on 2026-12-03).
    #[test]
    fn a_close_the_core_overran_still_hands_over_every_answer() {
        use futures::FutureExt as _;
        let minute = || Some(std::sync::Arc::new(crate::jitter::Jitter::new(60_000, 1)));
        // The core does not close within its deadline: none.
        let (_profile, mut bridge, _events) = crate::tests::embedded(None);
        bridge.jitter = minute();
        bridge.close_deadline = std::time::Duration::ZERO;
        let answer = bridge.request(kchess_contracts::calls::Usage {});
        bridge.close();
        assert!(bridge.tasks.is_empty());
        assert!(answer.now_or_never().is_some());
        // The core closes, and an answer never comes.
        let (_profile, mut bridge, _events) = crate::tests::embedded(None);
        bridge.jitter = minute();
        bridge.close_deadline = std::time::Duration::from_millis(50);
        let never = bridge.run(
            std::future::pending::<Result<(), kchess_contracts::CoreError>>(),
            false,
        );
        bridge.close();
        assert!(bridge.tasks.is_empty());
        assert!(never.now_or_never().is_some_and(|answer| answer.is_err()));
    }

    /// A call is waited on from when it is sent until its answer is taken or the call is dropped,
    /// a lookup's too: the end-to-end tests let real time pass only while one is.
    #[gpui_kit::test]
    fn calls_are_waited_on_until_answered_or_dropped(cx: &mut gpui_kit::TestAppContext) {
        let _core = cx.update(crate::tests::start_core);
        let core = cx.read(|cx| cx.global::<super::AppCore>().clone());
        let bridge = &core.bridge;
        assert_eq!(bridge.calls(), 0);
        let answer = bridge.request(kchess_contracts::calls::Usage {});
        let lookup = bridge.lookup(kchess_contracts::calls::Usage {});
        assert_eq!(bridge.calls(), 2);
        drop(lookup);
        assert_eq!(bridge.calls(), 1);
        assert!(futures::executor::block_on(answer).is_ok());
        assert_eq!(bridge.calls(), 0);
    }

    /// A test core given a stand-in Lichess asks it, never lichess.org.
    #[gpui_kit::test]
    fn a_test_core_asks_the_lichess_it_is_given(cx: &mut gpui_kit::TestAppContext) {
        use std::sync::{Arc, Mutex};
        let asked = Arc::new(Mutex::new(Vec::new()));
        let server = {
            let asked = Arc::clone(&asked);
            kchess_testkit::Server::start(move |request, out| {
                asked
                    .lock()
                    .expect("the requests")
                    .push(request.path().to_string());
                kchess_testkit::respond(out, 404, "text/plain", b"")
            })
            .expect("a stand-in Lichess")
        };
        let origin = server.base().to_string();
        let _core = cx.update(|cx| crate::tests::start_core_with_lichess(cx, Some(origin)));
        let core = cx.read(|cx| cx.global::<super::AppCore>().clone());
        let answer = core
            .bridge
            .request_now(kchess_contracts::calls::Crosstable {
                a: kchess_contracts::check::Username("alice".into()),
                b: kchess_contracts::check::Username("bob".into()),
            });
        assert!(answer.is_err(), "the stand-in has no crosstable");
        let asked = asked.lock().expect("the requests").clone();
        assert!(
            asked.iter().any(|path| path.contains("crosstable")),
            "asked {asked:?}"
        );
    }

    /// 2026-11-15: a cloud evaluation the next position replaced kept running in the core, since
    /// the app's call ran detached on the core's runtime; dropping it now ends the work.
    #[test]
    fn a_dropped_lookup_stops_its_work() {
        struct Dropped(std::sync::mpsc::Sender<()>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (sender, dropped) = std::sync::mpsc::channel();
        let (started, running) = std::sync::mpsc::channel();
        let lookup = super::run_on(
            runtime.handle(),
            async move {
                let _work = Dropped(sender);
                let _ = started.send(());
                std::future::pending::<Result<(), kchess_contracts::CoreError>>().await
            },
            true,
        );
        running.recv().unwrap();
        drop(lookup);
        assert!(
            dropped
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_ok(),
            "the work went on after its lookup was dropped"
        );
    }

    #[test]
    fn only_the_newest_read_without_later_changes_is_shown() {
        let mut reads = Reads::default();
        let older = reads.start();
        let newer = reads.start();
        // Answers in reverse order: the older one never replaces the newer.
        assert_eq!(reads.answer(newer), Answer::Show);
        assert_eq!(reads.answer(older), Answer::Superseded);
        // A local change after a read started: that read may predate it.
        let read = reads.start();
        reads.edited();
        assert_eq!(reads.answer(read), Answer::Again);
        let again = reads.start();
        assert_eq!(reads.answer(again), Answer::Show);
    }

    /// What reads each profile area again when another window writes it, or why nothing does.
    /// A new area does not compile here until that is decided.
    fn observed_by(area: ProfileArea) -> &'static str {
        match area {
            ProfileArea::Studies => "studies.rs",
            ProfileArea::PlayedGames => "played.rs",
            ProfileArea::Drills => "pages/practice/mistakes.rs",
            ProfileArea::Sessions => "pages/home: the game to continue",
            ProfileArea::Tournaments => "pages/tournaments: the events joined",
            ProfileArea::Repertoire => {
                "ignored: the repertoire trainer reads it each time it is shown, and a reload \
                 would replace the line being practised"
            }
            ProfileArea::LichessGames => "accounts/mod.rs: every write of it writes Accounts too",
            ProfileArea::Accounts | ProfileArea::Usage => "accounts/mod.rs",
            ProfileArea::DesktopSettings => "settings.rs: the SettingsSaved event",
            ProfileArea::Puzzles => "kchess-ui-data puzzle_db.rs",
            ProfileArea::VoiceHistory | ProfileArea::Engine | ProfileArea::Tablebases => {
                "pages/settings"
            }
            ProfileArea::ViewPreferences => "prefs.rs",
            ProfileArea::Broadcasts => "kchess-page-watch broadcasts.rs: the alerts shown",
            ProfileArea::Notifications => "apps/gpui notifications/centre.rs",
            ProfileArea::GameDb => "kchess-ui-data game_db.rs",
        }
    }

    #[test]
    fn every_write_of_lichess_games_also_writes_accounts() {
        for method in kchess_contracts::core_api::METHODS {
            if method.writes.contains(&ProfileArea::LichessGames) {
                assert!(
                    method.writes.contains(&ProfileArea::Accounts),
                    "{} writes Lichess games alone: {}",
                    method.name,
                    observed_by(ProfileArea::LichessGames)
                );
            }
        }
    }
}
