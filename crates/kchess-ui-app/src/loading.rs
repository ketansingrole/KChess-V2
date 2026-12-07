//! A page's requests to the core: the latest answer alone counts, the page says it is loading
//! until then, and a failure is logged as well as shown, as is an answer that the Lichess account
//! must connect again.

use std::future::Future;

use gpui_kit::*;
use kchess_contracts::types::Reply;
use kchess_contracts::{CoreError, Level};

/// One request of a page's: its answer is the page's only while no later one was sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn(u64);

/// Which of a page's requests is the latest: only its answer counts. It holds the waits for the
/// latest request's answers (`hold`): the next request (`start`, `invalidate`) drops them, which
/// cancels them, so a superseded load stops rather than running on for an answer nobody reads.
#[derive(Default)]
pub struct Epoch {
    turn: u64,
    /// The waits for the latest request's answer, and for the requests that follow from it.
    work: Vec<Task<()>>,
}

impl std::fmt::Debug for Epoch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Epoch")
            .field("turn", &self.turn)
            .field("held", &self.work.len())
            .finish()
    }
}

impl Epoch {
    /// A request goes out: answers to the ones before it no longer count, and their waits are
    /// dropped.
    pub fn start(&mut self) -> Turn {
        self.invalidate();
        Turn(self.turn)
    }

    /// Answers to every request so far no longer count, and their waits are dropped.
    pub fn invalidate(&mut self) {
        self.turn += 1;
        self.work.clear();
    }

    /// The latest request.
    pub fn current(&self) -> Turn {
        Turn(self.turn)
    }

    /// Whether `turn` is the latest request.
    pub fn is_current(&self, turn: Turn) -> bool {
        turn == Turn(self.turn)
    }

    /// Keep `task`, a wait for the latest request's answer (or for one that follows from it,
    /// asked under `current`), in place of detaching it: the next request drops it, which
    /// cancels it. A read the core makes with `AppCore::lookup` is then cancelled in the core
    /// too. Only for reads: a write must finish, and is detached.
    pub fn hold(&mut self, task: Task<()>) {
        self.work.retain(|held| !held.is_ready());
        self.work.push(task);
    }

    /// How many waits are held and not yet answered.
    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        self.work.iter().filter(|held| !held.is_ready()).count()
    }
}

impl std::fmt::Display for Turn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Where a page's loading of something is: whether it waits for an answer, what failed, and
/// whether Lichess answered that the account must connect again.
#[derive(Default)]
pub struct Loading {
    epoch: Epoch,
    busy: bool,
    error: Option<SharedString>,
    /// The latest answer was `Reply::NeedsReconnect`: the page offers to reconnect the account.
    reconnect: bool,
}

impl std::fmt::Debug for Loading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loading")
            .field("epoch", &self.epoch)
            .field("busy", &self.busy)
            .field("error", &self.error)
            .field("reconnect", &self.reconnect)
            .finish_non_exhaustive()
    }
}

impl Loading {
    /// A request goes out: answers to the ones before it no longer count.
    pub fn start(&mut self) -> Turn {
        self.busy = true;
        self.error = None;
        self.reconnect = false;
        self.epoch.start()
    }

    /// Ask the core for what the page shows, the way every page loads: answers to earlier loads no
    /// longer count, and their waits are dropped (`hold`), the page is busy until this one's
    /// answer, and a failure is logged under `area` and shown (`error`). `done` receives the
    /// latest answer, a failure included, to keep or clear what the page showed; `slot` finds
    /// this `Loading` in the view again.
    pub fn load<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        request: impl Future<Output = Result<T, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<T, CoreError>, &mut Context<V>) + 'static,
    ) {
        self.spawn_load(cx, area, slot, Loading::settle, request, done);
    }

    /// `load` for a call made as a Lichess account: an answer that the account must connect
    /// again is recorded (`needs_reconnect`) until the next request, and `done` still hears it.
    pub fn load_reply<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        request: impl Future<Output = Result<Reply<T>, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<Reply<T>, CoreError>, &mut Context<V>) + 'static,
    ) {
        self.spawn_load(cx, area, slot, Loading::settle_reply, request, done);
    }

    /// `load`'s and `load_reply`'s wait: `settle` ends the loading with the answer.
    fn spawn_load<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        settle: fn(&mut Loading, Turn, &str, &Result<T, CoreError>) -> bool,
        request: impl Future<Output = Result<T, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<T, CoreError>, &mut Context<V>) + 'static,
    ) {
        let turn = self.start();
        let task = cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |view, cx| {
                if settle(slot(view), turn, area, &answer) {
                    done(view, answer, cx);
                    cx.notify();
                }
            })
            .ok();
        });
        self.hold(task);
    }

    /// The answer to `turn` arrived: whether it is the latest request's, which ends the loading,
    /// and if it failed, the failure is logged under `area` and shown.
    pub fn settle<T>(&mut self, turn: Turn, area: &str, answer: &Result<T, CoreError>) -> bool {
        if !self.answered(turn) {
            return false;
        }
        if let Err(cause) = answer {
            self.failed(area, cause);
        }
        true
    }

    /// `settle` for a call made as a Lichess account: whether the account must connect again is
    /// the latest answer's to say (`needs_reconnect`).
    pub fn settle_reply<T>(
        &mut self,
        turn: Turn,
        area: &str,
        answer: &Result<Reply<T>, CoreError>,
    ) -> bool {
        if !self.settle(turn, area, answer) {
            return false;
        }
        self.reconnect = needs_reconnect(answer);
        true
    }

    /// Nothing is asked after all (no account to ask for): earlier answers no longer count, and
    /// no failure is shown.
    pub fn stop(&mut self) {
        self.epoch.invalidate();
        self.busy = false;
        self.error = None;
        self.reconnect = false;
    }

    /// Nothing is asked because what would be asked is wrong (a name that cannot be one): earlier
    /// answers no longer count, and `message` is shown as the failure.
    pub fn refuse(&mut self, message: impl Into<SharedString>) {
        self.stop();
        self.error = Some(message.into());
    }

    /// What failed is fine now (a later save worked): no failure is shown, nor a reconnect.
    pub fn clear_error(&mut self) {
        self.error = None;
        self.reconnect = false;
    }

    /// Show `message` in place of the failure's own (the logged one stays the core's).
    pub fn show_error(&mut self, message: impl Into<SharedString>) {
        self.error = Some(message.into());
    }

    /// Keep `task`, a wait for the latest request's answer or for one that follows from it
    /// (`current`), in place of detaching it: the next request drops it, which cancels it
    /// (`Epoch::hold`). Only for reads: a write must finish, and is detached.
    pub fn hold(&mut self, task: Task<()>) {
        self.epoch.hold(task);
    }

    /// How many waits are held and not yet answered.
    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        self.epoch.held()
    }

    /// The latest request, for the requests that follow from its answer (a player's games after
    /// their profile): they count only while it is still the latest.
    pub fn current(&self) -> Turn {
        self.epoch.current()
    }

    /// Whether `turn` is the latest request, without ending the loading.
    pub fn is_current(&self, turn: Turn) -> bool {
        self.epoch.is_current(turn)
    }

    /// The answer to `turn` arrived: whether it is the latest request's, which ends the loading.
    pub fn answered(&mut self, turn: Turn) -> bool {
        if !self.epoch.is_current(turn) {
            return false;
        }
        self.busy = false;
        true
    }

    /// The request failed: logged under `area`, and shown as its message.
    pub fn failed(&mut self, area: &str, cause: &CoreError) {
        crate::log::write(Level::Warn, area, &format!("{cause:#}"));
        self.error = Some(cause.message.clone().into());
    }

    /// A request that followed from this one's answer (or an action on what it read) answered
    /// that the account must connect again: shown as `needs_reconnect` until the next request.
    pub fn show_reconnect(&mut self) {
        self.reconnect = true;
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Whether Lichess answered that the account must connect again: the page offers to
    /// reconnect it (`widgets::reconnect_banner`).
    pub fn needs_reconnect(&self) -> bool {
        self.reconnect
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }
}

/// A failure the page shows outside a `Loading` (an action's, a stream's): logged under `area`,
/// and its message to show.
pub fn failure(area: &str, cause: &CoreError) -> String {
    crate::log::write(Level::Warn, area, &format!("{cause:#}"));
    cause.message.clone()
}

/// Whether a call made as a Lichess account answered that the account must connect again, for
/// an answer read outside a `Loading` (one of several writes under way at once).
pub fn needs_reconnect<T>(answer: &Result<Reply<T>, CoreError>) -> bool {
    matches!(answer, Ok(Reply::NeedsReconnect))
}

/// Ask the core for something the page shows when it can: its answer goes to `done`, and a
/// failure is logged under `area`, the page keeping what it showed.
pub fn fetch<V: 'static, T: 'static>(
    cx: &mut Context<V>,
    area: &'static str,
    request: impl Future<Output = Result<T, CoreError>> + 'static,
    done: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| match request.await {
        Ok(answer) => {
            this.update(cx, |this, cx| {
                done(this, answer, cx);
                cx.notify();
            })
            .ok();
        }
        Err(cause) => crate::log::write(Level::Warn, area, &format!("{cause:#}")),
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::Loading;
    use kchess_contracts::CoreError;
    use kchess_contracts::types::Reply;

    /// A failed load shows the person its plain words, and the log keeps the cause behind them.
    #[test]
    fn a_failure_is_shown_in_plain_words_and_logged_with_its_cause() {
        crate::log::testing::logged();
        let mut loading = Loading::default();
        let turn = loading.start();
        let cause = CoreError::wrap(
            "Could not open the game database.",
            "unable to open database file",
        );
        assert!(loading.settle(turn, "loading-cause-test", &Err::<u32, _>(cause)));
        assert_eq!(
            loading.error().map(|error| error.as_ref()),
            Some("Could not open the game database.")
        );
        let shown = super::failure(
            "failure-cause-test",
            &CoreError::wrap("Could not save the games there.", "permission denied"),
        );
        assert_eq!(shown, "Could not save the games there.");
        let log = crate::log::testing::logged();
        assert!(
            log.contains(
                "[loading-cause-test] Could not open the game database. (unable to open database file)"
            ),
            "{log}"
        );
        assert!(
            log.contains(
                "[failure-cause-test] Could not save the games there. (permission denied)"
            ),
            "{log}"
        );
    }

    /// An answer that the account must connect again is recorded until the next request or a
    /// later answer; a failure of another kind never asks for it, nor does a stale answer.
    #[test]
    fn a_reconnect_answer_is_recorded_until_the_next_request() {
        let mut loading = Loading::default();
        let turn = loading.start();
        assert!(loading.settle_reply(turn, "loading-test", &Ok(Reply::<u32>::NeedsReconnect)));
        assert!(loading.needs_reconnect() && !loading.busy());
        assert!(
            loading.error().is_none(),
            "asking to reconnect is not a failure"
        );

        loading.start();
        assert!(!loading.needs_reconnect(), "a new request clears it");

        let turn = loading.current();
        loading.settle_reply(turn, "loading-test", &Ok(Reply::<u32>::NeedsReconnect));
        assert!(loading.needs_reconnect());
        // A success arriving for the same request (a write after a read) clears it too.
        loading.settle_reply(turn, "loading-test", &Ok(Reply::Done(7)));
        assert!(!loading.needs_reconnect(), "a success clears it");

        let turn = loading.start();
        loading.settle_reply(
            turn,
            "loading-test",
            &Err::<Reply<u32>, _>(CoreError::new("offline")),
        );
        assert!(
            !loading.needs_reconnect(),
            "another failure does not ask to reconnect"
        );
        assert_eq!(loading.error().map(|error| error.as_ref()), Some("offline"));

        let stale = loading.start();
        let latest = loading.start();
        assert!(!loading.settle_reply(stale, "loading-test", &Ok(Reply::<u32>::NeedsReconnect)));
        assert!(!loading.needs_reconnect(), "a stale answer does not count");
        loading.settle_reply(latest, "loading-test", &Ok(Reply::Done(1)));

        loading.show_reconnect();
        assert!(loading.needs_reconnect());
        loading.clear_error();
        assert!(!loading.needs_reconnect());
        loading.show_reconnect();
        loading.stop();
        assert!(!loading.needs_reconnect(), "nothing asked asks nothing");

        assert!(super::needs_reconnect(&Ok::<_, CoreError>(
            Reply::<u32>::NeedsReconnect
        )));
        assert!(!super::needs_reconnect(&Ok::<_, CoreError>(Reply::Done(1))));
        assert!(!super::needs_reconnect(&Err::<Reply<u32>, _>(
            CoreError::new("x")
        )));
    }

    /// `load_reply`: the latest answer's reconnect shows, and `done` still hears it.
    #[gpui_kit::test]
    fn load_reply_records_a_reconnect(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;

        #[derive(Default)]
        struct Page {
            loading: Loading,
            heard: Option<bool>,
        }
        let page = cx.new(|_| Page::default());
        page.update(cx, |page, cx| {
            page.loading.load_reply(
                cx,
                "loading-test",
                |page: &mut Page| &mut page.loading,
                async { Ok::<_, CoreError>(Reply::<u32>::NeedsReconnect) },
                |page, answer, _| page.heard = Some(super::needs_reconnect(&answer)),
            );
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert!(page.loading.needs_reconnect() && !page.loading.busy());
            assert_eq!(page.heard, Some(true));
        });
        page.update(cx, |page, cx| {
            page.loading.load_reply(
                cx,
                "loading-test",
                |page: &mut Page| &mut page.loading,
                async { Ok::<_, CoreError>(Reply::Done(3u32)) },
                |page, answer, _| page.heard = Some(super::needs_reconnect(&answer)),
            );
            assert!(!page.loading.needs_reconnect(), "loading again clears it");
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert!(!page.loading.needs_reconnect());
            assert_eq!(page.heard, Some(false));
        });
    }

    /// An answer to a request made before the latest one is dropped, and loading goes on.
    #[test]
    fn a_stale_answer_does_not_count() {
        let mut loading = Loading::default();
        let first = loading.start();
        let second = loading.start();
        assert!(!loading.answered(first));
        assert!(loading.busy());
        assert!(loading.answered(second));
        assert!(!loading.busy());
        loading.failed("loading-test", &CoreError::new("offline"));
        assert_eq!(loading.error().map(|error| error.as_ref()), Some("offline"));
        assert!(loading.start() != second && loading.error().is_none());
        loading.stop();
        assert!(!loading.busy());
    }

    /// Nothing asked shows no failure; a refused request shows its own message.
    #[test]
    fn stopping_clears_the_failure_and_refusing_shows_its_own() {
        let mut loading = Loading::default();
        let turn = loading.start();
        loading.failed("loading-test", &CoreError::new("offline"));
        loading.stop();
        assert!(loading.error().is_none() && !loading.busy());
        assert!(
            !loading.is_current(turn),
            "an answer from before stopping no longer counts"
        );
        loading.start();
        loading.refuse("Enter a name");
        assert_eq!(
            loading.error().map(|error| error.as_ref()),
            Some("Enter a name")
        );
        assert!(!loading.busy());
        let turn = loading.start();
        assert!(loading.is_current(turn) && loading.current() == turn);
        loading.show_error("Lichess is busy");
        assert_eq!(
            loading.error().map(|error| error.as_ref()),
            Some("Lichess is busy")
        );
        loading.clear_error();
        assert!(
            loading.error().is_none() && loading.busy(),
            "only the failure is cleared"
        );
    }

    /// A failure the page shows reaches the log too, under its area.
    #[test]
    fn a_shown_failure_is_logged() {
        crate::tests::logged();
        let shown = super::failure("loading-test-area", &CoreError::new("the disk is full"));
        assert_eq!(shown, "the disk is full");
        let mut loading = Loading::default();
        let turn = loading.start();
        let settled = loading.settle(
            turn,
            "loading-test-settle",
            &Err::<(), _>(CoreError::new("no answer")),
        );
        assert!(settled && !loading.busy());
        assert_eq!(
            loading.error().map(|error| error.as_ref()),
            Some("no answer")
        );
        let log = crate::tests::logged();
        assert!(
            log.contains("[loading-test-area] the disk is full"),
            "{log}"
        );
        assert!(log.contains("[loading-test-settle] no answer"), "{log}");
    }

    /// `load`: only the latest request's answer reaches the page, a failure included, however
    /// the answers interleave (`SEED=<n>` replays an order); a stale failure is never shown.
    #[gpui_kit::test(iterations = 64)]
    fn load_shows_only_the_latest_answer(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;

        #[derive(Default)]
        struct Page {
            loading: Loading,
            shown: Vec<Result<u64, String>>,
        }
        const REQUESTS: u64 = 6;
        let executor = cx.executor();
        let page = cx.new(|_| Page::default());
        page.update(cx, |page, cx| {
            for request in 0..REQUESTS {
                let delay = executor.simulate_random_delay();
                // Every answer but the last fails: none of those failures may show.
                let answer = async move {
                    delay.await;
                    if request + 1 == REQUESTS {
                        Ok(request)
                    } else {
                        Err(CoreError::new(format!("failure {request}")))
                    }
                };
                page.loading.load(
                    cx,
                    "loading-test",
                    |page: &mut Page| &mut page.loading,
                    answer,
                    |page, answer, _| page.shown.push(answer.map_err(|cause| cause.message)),
                );
            }
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert_eq!(
                page.shown,
                [Ok(REQUESTS - 1)],
                "only the latest answer shows"
            );
            assert!(!page.loading.busy());
            assert!(page.loading.error().is_none(), "no stale failure shows");
        });
    }

    /// A load a later one supersedes is cancelled, not left to wait on for an answer nobody
    /// reads: its wait is dropped, and with it the request (a `lookup` stops in the core too).
    /// Before, the superseded wait ran on detached and its answer was only ignored.
    #[gpui_kit::test]
    fn a_superseded_load_is_cancelled(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_contracts::calls;
        use kchess_contracts::types::UsageReport;

        #[derive(Default)]
        struct Page {
            loading: Loading,
            shown: Option<u64>,
        }
        let script = cx.update(crate::scripted::start);
        let mut asked = 0;
        script.on::<calls::Usage>(move |_| {
            asked += 1;
            Ok(UsageReport {
                db_bytes: asked,
                ..UsageReport::default()
            })
        });
        let hold = script.hold::<calls::Usage>();
        let page = cx.new(|_| Page::default());
        let load = |page: &mut Page, cx: &mut gpui_kit::Context<Page>| {
            let usage = cx.global::<crate::core::AppCore>().lookup(calls::Usage {});
            page.loading.load(
                cx,
                "loading-test",
                |page: &mut Page| &mut page.loading,
                usage,
                |page, answer, _| page.shown = answer.ok().map(|usage| usage.db_bytes),
            );
        };
        page.update(cx, load);
        cx.run_until_parked();
        assert_eq!(hold.waiting(), 1, "the first load waits");
        page.update(cx, load);
        cx.run_until_parked();
        assert_eq!(hold.held(), 2, "both were asked");
        assert_eq!(hold.waiting(), 1, "the first load's wait was dropped");
        page.read_with(cx, |page, _| assert_eq!(page.loading.held(), 1));
        hold.release();
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert_eq!(page.shown, Some(2), "the latest answer shows");
            assert!(!page.loading.busy());
            assert_eq!(page.loading.held(), 0);
        });
    }

    /// A wait held by an `Epoch` is dropped by its next request and by `invalidate`; one asked
    /// under the same request stays.
    #[gpui_kit::test]
    fn an_epoch_drops_the_waits_of_earlier_requests(cx: &mut gpui_kit::TestAppContext) {
        use std::cell::Cell;
        use std::rc::Rc;

        struct Dropped(Rc<Cell<usize>>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let dropped = Rc::new(Cell::new(0));
        let never = |dropped: &Rc<Cell<usize>>, cx: &mut gpui_kit::TestAppContext| {
            let guard = Dropped(dropped.clone());
            cx.spawn(async move |_| {
                let _guard = guard;
                std::future::pending::<()>().await;
            })
        };
        let mut epoch = super::Epoch::default();
        epoch.start();
        epoch.hold(never(&dropped, cx));
        epoch.hold(never(&dropped, cx));
        cx.run_until_parked();
        assert_eq!((epoch.held(), dropped.get()), (2, 0));
        let turn = epoch.start();
        cx.run_until_parked();
        assert_eq!(
            (epoch.held(), dropped.get()),
            (0, 2),
            "a new request drops them"
        );
        epoch.hold(never(&dropped, cx));
        assert!(epoch.is_current(turn));
        epoch.invalidate();
        cx.run_until_parked();
        assert_eq!(
            (epoch.held(), dropped.get()),
            (0, 3),
            "invalidating drops it"
        );
    }

    /// `load`'s failure is shown, and `done` still hears of it to clear what it showed.
    #[gpui_kit::test]
    fn load_shows_the_latest_failure(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;

        #[derive(Default)]
        struct Page {
            loading: Loading,
            report: Option<u32>,
        }
        let page = cx.new(|_| Page {
            report: Some(7),
            ..Page::default()
        });
        page.update(cx, |page, cx| {
            page.loading.load(
                cx,
                "loading-test",
                |page: &mut Page| &mut page.loading,
                async { Err::<u32, _>(CoreError::new("Lichess did not answer")) },
                |page, answer, _| page.report = answer.ok(),
            );
            assert!(page.loading.busy());
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert!(!page.loading.busy());
            assert_eq!(page.report, None);
            assert_eq!(
                page.loading.error().map(|error| error.as_ref()),
                Some("Lichess did not answer")
            );
        });
    }

    /// `fetch` hands its answer to the page; a failure is logged, and the page keeps what it
    /// showed.
    #[gpui_kit::test]
    fn fetch_shows_an_answer_and_logs_a_failure(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;

        struct Page {
            shown: Option<u32>,
        }
        let page = cx.new(|_| Page { shown: None });
        page.update(cx, |_, cx| {
            super::fetch(
                cx,
                "fetch-test",
                async { Ok::<u32, CoreError>(7) },
                |page, answer, _| page.shown = Some(answer),
            );
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| assert_eq!(page.shown, Some(7)));
        let before = crate::tests::logged_in("fetch-test");
        page.update(cx, |_, cx| {
            super::fetch(
                cx,
                "fetch-test",
                async { Err::<u32, _>(CoreError::new("Lichess did not answer")) },
                |page, answer, _| page.shown = Some(answer),
            );
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| assert_eq!(page.shown, Some(7)));
        assert_eq!(crate::tests::logged_in("fetch-test"), before + 1);
    }

    /// Answers come back in whatever order the core sends them: GPUI's test scheduler runs the
    /// tasks in a different order under each seed (`SEED=<n>` replays one). The page shows the
    /// latest request's answer however the earlier ones interleave with it, and stops loading.
    #[gpui_kit::test(iterations = 64)]
    fn the_latest_request_wins_in_any_order_of_answers(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;

        #[derive(Default)]
        struct Page {
            loading: Loading,
            shown: Option<u64>,
            answers: u64,
        }
        const REQUESTS: u64 = 6;
        let executor = cx.executor();
        let page = cx.new(|_| Page::default());
        page.update(cx, |page, cx| {
            for request in 0..REQUESTS {
                let turn = page.loading.start();
                let delay = executor.simulate_random_delay();
                cx.spawn(async move |this, cx| {
                    delay.await;
                    this.update(cx, |page: &mut Page, _| {
                        page.answers += 1;
                        if page.loading.answered(turn) {
                            page.shown = Some(request);
                        }
                    })
                    .ok();
                })
                .detach();
            }
        });
        cx.run_until_parked();
        page.read_with(cx, |page, _| {
            assert_eq!(page.answers, REQUESTS, "every answer arrived");
            assert_eq!(
                page.shown,
                Some(REQUESTS - 1),
                "only the latest request's shows"
            );
            assert!(!page.loading.busy());
        });
    }
}
