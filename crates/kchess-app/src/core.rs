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
    /// The method whose answers are held back, and when they go (`hold`).
    #[cfg(any(test, feature = "test-support"))]
    held: Held,
}

/// The method whose answers are held back, and the signal that releases them.
#[cfg(any(test, feature = "test-support"))]
type Held = Arc<std::sync::Mutex<Option<(&'static str, tokio::sync::watch::Receiver<bool>)>>>;

/// The held method, as a test that panicked while holding it left it.
#[cfg(any(test, feature = "test-support"))]
fn held(
    held: &Held,
) -> std::sync::MutexGuard<'_, Option<(&'static str, tokio::sync::watch::Receiver<bool>)>> {
    held.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    pub fn stop_holding(&self) {
        held(&self.held).take();
    }

    /// The calls held so far: a test waits for one the app sends only after another answer.
    pub fn held(&self) -> usize {
        let holding = usize::from(held(&self.held).is_some());
        self.release.receiver_count() - holding
    }

    /// The answers held reach the app.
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
            #[cfg(any(test, feature = "test-support"))]
            held: Arc::default(),
        }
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
    pub fn connection(&self) -> u64 {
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
        let task = self.runtime.spawn(work);
        async move {
            let _waiting = waiting;
            task.await
                .unwrap_or_else(|_| Err(CoreError::new("The KChess core stopped")))
        }
    }

    /// `request` for a lookup a newer one replaces: dropped before its answer, it cancels the
    /// call in the core rather than leaving it to run for nobody.
    pub fn lookup<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        let waiting = Waiting::start(&self.waiting);
        let answer = self.held_back::<C, _>(self.handle.request(call));
        let answer = abortable(self.runtime.handle(), answer);
        async move {
            let _waiting = waiting;
            answer.await
        }
    }

    /// The calls this app has sent the core and not yet had answered: none while it waits on
    /// nothing. The end-to-end tests let real time pass for the core's threads only while some
    /// are (`Harness::settle`).
    pub fn waiting(&self) -> usize {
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
        let answer = self.held_back::<C, _>(self.handle.request(call));
        self.spawn(answer)
    }

    /// `answer`, held back while a test holds the answers to `C` (`CoreBridge::hold`).
    #[cfg(any(test, feature = "test-support"))]
    fn held_back<C: CoreCall, F: Future<Output: Send> + Send + 'static>(
        &self,
        answer: F,
    ) -> impl Future<Output = F::Output> + Send + 'static + use<C, F> {
        let release = held(&self.held)
            .as_ref()
            .filter(|(method, _)| *method == C::METHOD)
            .map(|(_, released)| released.clone());
        async move {
            let answer = answer.await;
            if let Some(mut release) = release {
                // The sender is dropped only after it released them.
                release.wait_for(|released| *released).await.ok();
            }
            answer
        }
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn held_back<C: CoreCall, F: Future<Output: Send> + Send + 'static>(
        &self,
        answer: F,
    ) -> impl Future<Output = F::Output> + Send + 'static + use<C, F> {
        answer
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
        self.runtime.block_on(answer)
    }

    /// The answer to the host request `id`.
    pub fn reply(
        &self,
        id: u64,
        reply: HostReply,
    ) -> impl Future<Output = Result<(), CoreError>> + use<> {
        self.spawn(self.handle.reply(id, reply))
    }

    /// Done with the core: an embedded one cancels its work and releases the profile, waiting at
    /// most a few seconds; the shared core closes on its own once no window uses it.
    #[track_caller]
    pub fn close(&self) {
        crate::slow_calls::call("the core closing (AppCore::close)");
        let handle = self.handle.clone();
        let closing = self.runtime.spawn(async move { handle.close().await });
        self.runtime
            .block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(5), closing).await
            })
            .map_err(|_| "The core did not close within 5 s")
            .warn_on_err();
    }
}

/// Runs `work` on `runtime`; the future resolves on any executor, and dropped first it aborts
/// the work, which drops the core call with it.
fn abortable<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
    runtime: &tokio::runtime::Handle,
    work: W,
) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
    struct Abort(tokio::task::AbortHandle);
    impl Drop for Abort {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let task = runtime.spawn(work);
    let abort = Abort(task.abort_handle());
    async move {
        let _abort = abort;
        task.await
            .unwrap_or_else(|_| Err(CoreError::new("The KChess core stopped")))
    }
}

/// Orders a surface's reads of the profile : only the newest
/// read is shown, and one started before a local change is read again rather than shown over it.
#[derive(Default)]
pub struct Reads {
    latest: u64,
    edits: u64,
}

/// A read in flight: which one it was, and the local changes made before it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    id: u64,
    edits: u64,
}

/// The local changes made by some moment: a change whose answer carries the data too (a sync's)
/// was sent then, and a change shown since makes that answer out of date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edits(u64);

/// What to do with a read's answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Show,
    /// A newer read was started: drop this one.
    Superseded,
    /// A local change came after the read started: read again.
    Again,
}

impl Reads {
    pub fn start(&mut self) -> Read {
        self.latest += 1;
        Read {
            id: self.latest,
            edits: self.edits,
        }
    }

    /// A local change was made (sent to the core, or shown before it is).
    pub fn edited(&mut self) {
        self.edits += 1;
    }

    /// The local changes so far, for `edited_since`. Unlike `start`, it leaves the reads in
    /// flight current.
    pub fn edits(&self) -> Edits {
        Edits(self.edits)
    }

    /// Whether a local change was made since `before`.
    pub fn edited_since(&self, before: Edits) -> bool {
        self.edits != before.0
    }

    pub fn answer(&self, read: Read) -> Answer {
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
pub fn on_profile_change(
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

    /// A call is waited on from when it is sent until its answer is taken or the call is dropped,
    /// a lookup's too: the end-to-end tests let real time pass only while one is.
    #[gpui_kit::test]
    fn calls_are_waited_on_until_answered_or_dropped(cx: &mut gpui_kit::TestAppContext) {
        let _core = cx.update(crate::tests::start_core);
        let core = cx.read(|cx| cx.global::<super::AppCore>().clone());
        let bridge = &core.bridge;
        assert_eq!(bridge.waiting(), 0);
        let answer = bridge.request(kchess_contracts::calls::Usage {});
        let lookup = bridge.lookup(kchess_contracts::calls::Usage {});
        assert_eq!(bridge.waiting(), 2);
        drop(lookup);
        assert_eq!(bridge.waiting(), 1);
        assert!(futures::executor::block_on(answer).is_ok());
        assert_eq!(bridge.waiting(), 0);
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
        let lookup = super::abortable(runtime.handle(), async move {
            let _work = Dropped(sender);
            let _ = started.send(());
            std::future::pending::<Result<(), kchess_contracts::CoreError>>().await
        });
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
            ProfileArea::LichessGames => "accounts.rs: every write of it writes Accounts too",
            ProfileArea::Accounts | ProfileArea::Usage => "accounts.rs",
            ProfileArea::DesktopSettings => "settings.rs: the SettingsSaved event",
            ProfileArea::Puzzles => "puzzle_db.rs",
            ProfileArea::VoiceHistory | ProfileArea::Engine | ProfileArea::Tablebases => {
                "pages/settings"
            }
            ProfileArea::ViewPreferences => "prefs.rs",
            ProfileArea::Broadcasts => "kchess-watch broadcasts.rs: the alerts shown",
            ProfileArea::Notifications => "apps/gpui notifications/centre.rs",
            ProfileArea::GameDb => "kchess-board game_db.rs",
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
