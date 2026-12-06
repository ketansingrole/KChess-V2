//! What the board's tests and the pages' share: the app as a board page needs it, over a
//! scripted core (`Started::scripted`, deterministic: answers come when the test says, on GPUI's
//! executor, with no core built) or a real one (`Started::new`, feature `real-core`, waited for in
//! real time).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, IntoElement, Render, Subscription, Task, Window,
};
use kchess_contracts::calls;
use kchess_contracts::types::Assistance;
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};

/// The app as a board page needs it: a core of the test's own, Settings, the accounts, what the
/// pages know of the live Lichess game (none is played: engine help is as the core lends it), the
/// theme and voice, and a window to put the page's views in.
pub struct Started {
    cx: gpui_kit::TestAppContext,
    window: AnyWindowHandle,
    /// The real core's profile (`kchess_ui_app::tests::TestCore`), removed with the app; `None` on a
    /// scripted core.
    _core: Option<Box<dyn std::any::Any>>,
    /// Standing in for the app's live game, which none is played here (`follow_assistance`).
    _assistance: Option<(Subscription, Task<()>)>,
}

/// Reports of the core's engine help seen, so that a status answer asked before one is known for
/// out of date: the report is newer.
#[derive(Clone, Default)]
struct Reports(Rc<Cell<u64>>);

impl Reports {
    fn seen(&self) -> u64 {
        self.0.get()
    }

    fn report(&self) {
        self.0.set(self.0.get() + 1);
    }

    /// No report came since `asked` were seen.
    fn none_since(&self, asked: u64) -> bool {
        self.0.get() == asked
    }
}

/// What the app's live game does as it starts, with no game to play: asks the core for a game
/// left running, and lends engine help as the core says (`online:assistance`, whose lock is the
/// one that counts). A status answer older than a report is dropped, as the game drops it.
fn follow_assistance(cx: &mut App) -> (Subscription, Task<()>) {
    let core = cx.global::<AppCore>().clone();
    let reports = Reports::default();
    let tell = |assistance: Assistance, cx: &mut App| {
        crate::live_game::handle(cx).update(cx, |live, cx| {
            let pause = match assistance {
                Assistance::Allowed => None,
                Assistance::LiveGame => Some(crate::live_game::Pause::LiveGame),
                Assistance::Unverified => Some(crate::live_game::Pause::Unverified),
                Assistance::Arena => Some(crate::live_game::Pause::Arena),
            };
            live.set(pause, false, cx)
        });
    };
    let resume = core.request(calls::ResumeOnline {});
    let status = core.request(calls::AssistanceStatus {});
    let seen = reports.clone();
    let asked = reports.seen();
    let answered = cx.spawn(async move |cx| {
        resume.await.expect("the check for a game in progress");
        let assistance = status.await.expect("the core's engine help");
        cx.update(|cx| {
            if seen.none_since(asked) {
                tell(assistance, cx);
            }
        });
    });
    let reported = cx.subscribe(&core.events, move |_, event: &ClientEvent, cx| {
        if let ClientEvent::Event(CoreEvent::Assistance(assistance)) = event {
            reports.report();
            tell(*assistance, cx);
        }
    });
    (reported, answered)
}

/// What the app starts beside its core that a board page reads: Settings, the accounts, the live
/// game, the game databases, the theme and voice.
fn init_app(cx: &mut App) {
    kchess_ui_app::settings::init_for_tests(cx);
    kchess_ui_app::accounts::init(cx);
    crate::live_game::init(cx);
    crate::game_db::init(cx);
    let colors = kchess_ui::theme::colors("kchess", &[], false);
    cx.set_global(kchess_ui::theme::Palette::of(&colors, false));
    crate::voice::init(cx);
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
    }
}

impl Started {
    /// The app as a board page needs it, over a scripted core: the test says what each call
    /// answers (`kchess_ui_app::scripted::Script`). No Lichess game is in progress and engine help is
    /// lent, as a fresh profile's core says; every other call fails until scripted.
    pub fn scripted(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Started, kchess_ui_app::scripted::Script) {
        let script = Started::scripted_core(cx);
        let mut started = Started::open(cx, None);
        started._assistance = Some(cx.update(follow_assistance));
        started.cx.run_until_parked();
        (started, script)
    }

    /// `scripted` for the app's own live game, which tells the pages what they know of it
    /// itself: nothing stands in for it. As `bare`, but every answer is in once the executor
    /// parks: none lands later, from the core's threads, in the middle of a test.
    pub fn scripted_bare(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Started, kchess_ui_app::scripted::Script) {
        let script = Started::scripted_core(cx);
        let started = Started::open(cx, None);
        started.cx.run_until_parked();
        (started, script)
    }

    /// The scripted core and the app beside it, with no Lichess game in progress and engine
    /// help lent.
    fn scripted_core(cx: &mut gpui_kit::TestAppContext) -> kchess_ui_app::scripted::Script {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let script = kchess_ui_app::scripted::start(cx);
            script
                .answer::<calls::ResumeOnline>(None)
                .answer::<calls::AssistanceStatus>(Assistance::Allowed);
            init_app(cx);
            script
        })
    }

    #[cfg(any(test, feature = "real-core"))]
    pub fn new(cx: &mut gpui_kit::TestAppContext) -> Started {
        Started::with_lichess(cx, None)
    }

    /// `new`, with the core's Lichess at `origin` (a local stand-in, `kchess_testkit::Server`).
    #[cfg(any(test, feature = "real-core"))]
    pub fn with_lichess(cx: &mut gpui_kit::TestAppContext, origin: Option<String>) -> Started {
        let mut started = Started::bare(cx, origin);
        started._assistance = Some(cx.update(follow_assistance));
        started
    }

    /// `with_lichess` for the app's own live game, which tells the pages what they know of it
    /// (`live_game`) itself: nothing stands in for it.
    #[cfg(any(test, feature = "real-core"))]
    pub fn bare(cx: &mut gpui_kit::TestAppContext, origin: Option<String>) -> Started {
        // The core answers on its Tokio threads; the test waits for them in real time.
        cx.executor().allow_parking();
        let core = cx.update(|cx| {
            gpui_kit::init(cx);
            let core = kchess_ui_app::tests::start_core_delivering(cx, origin);
            init_app(cx);
            core
        });
        Started::open(cx, Some(Box::new(core)))
    }

    /// The window the page's views go in, over the core started already.
    fn open(cx: &mut gpui_kit::TestAppContext, core: Option<Box<dyn std::any::Any>>) -> Started {
        let window = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Blank))
                .expect("a window")
                .0
        });
        Started {
            cx: cx.clone(),
            window,
            _core: core,
            _assistance: None,
        }
    }

    /// Work in the window, as a page's views are made and changed.
    pub fn with_window<R>(&mut self, work: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx
            .update_window(self.window, |_, window, cx| work(window, cx))
            .expect("the window")
    }

    /// Draw `view` in a window of its own, as the shell shows a page, and hand the window drawn to
    /// `read`: what it shows is read from its accessible names (`gpui_kit::test::TestQueryExt`).
    pub fn draw<V: Render, R>(
        &mut self,
        view: &gpui_kit::Entity<V>,
        read: impl FnOnce(&mut Window) -> R,
    ) -> R {
        let shown = view.clone();
        let window = self.cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, move |_, _| shown)
                .expect("a window")
                .0
        });
        self.cx.run_until_parked();
        self.cx
            .update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                read(window)
            })
            .expect("the window")
    }

    /// Accounts holding `username` alone, connected to Lichess or not, as the pages read them. Set
    /// once the core's own read of the accounts has landed, which would replace them.
    pub fn with_account(&mut self, username: &str, connected: bool) {
        self.wait_for("the accounts read", |_, cx| {
            kchess_ui_app::accounts::handle(cx).read(cx).data.is_some()
        });
        let username = username.to_string();
        self.with_window(|_, cx| {
            let settings = kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core;
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
                accounts.data = Some(kchess_contracts::types::AppData {
                    settings,
                    accounts: vec![kchess_contracts::types::Account {
                        username,
                        connected,
                        last_synced_at: None,
                        synced_play_time: None,
                        game_alerts: true,
                    }],
                    game_count: 0,
                });
                cx.notify();
            });
        });
    }

    /// Wait until `ready` holds; `what` names it on failure. A real core answers on its own
    /// threads, so the test looks again every 5 ms of real time for up to 30 s, as the app's
    /// end-to-end harness does; over a scripted core only GPUI's clock moves.
    pub fn wait_for(&mut self, what: &str, ready: impl FnMut(&mut Window, &mut App) -> bool) {
        self.wait_within(Duration::from_secs(30), what, ready);
    }

    /// `wait_for`, failing after `limit`: for an answer the core gives at once, so that a test
    /// whose answer never comes fails promptly instead of running into the runner's timeout.
    pub fn wait_within(
        &mut self,
        limit: Duration,
        what: &str,
        mut ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        const POLL: Duration = Duration::from_millis(5);
        let started = Instant::now();
        while !self.with_window(&mut ready) {
            assert!(
                started.elapsed() < limit,
                "timed out after {limit:?} waiting for {what}"
            );
            // A real core answers on its own threads, in real time; a scripted one on this
            // executor, so its waits take none.
            if self._core.is_some() {
                std::thread::sleep(POLL);
            }
            self.cx.executor().advance_clock(POLL);
            self.cx.run_until_parked();
        }
    }

    /// Wait until the core's startup check for a live Lichess game has ended and engine help is
    /// lent (a profile with no account has nothing to find). The core ends it at once, so a
    /// board that never lifts the lock fails within 10 s instead of hanging until the runner's
    /// timeout.
    pub fn wait_for_engine_help(&mut self) {
        self.wait_within(
            Duration::from_secs(10),
            "the startup check to end",
            |_, cx| crate::live_game::handle(cx).read(cx).assistance_allowed(),
        );
    }

    /// The test's app, to run its tasks or read its state.
    pub fn cx(&mut self) -> &mut gpui_kit::TestAppContext {
        &mut self.cx
    }
}

#[cfg(test)]
mod tests {
    use super::Started;

    /// A status answer counts only while no report has come since it was asked: a report is
    /// newer.
    #[test]
    fn a_report_outdates_the_status_answer() {
        let reports = super::Reports::default();
        let asked = reports.seen();
        assert!(reports.none_since(asked));
        reports.report();
        assert!(!reports.none_since(asked));
        let again = reports.seen();
        assert!(reports.none_since(again));
        reports.report();
        assert!(!reports.none_since(again));
    }

    /// A wait looks until what it waits for holds, and no longer.
    #[gpui_kit::test]
    fn a_wait_lasts_until_it_holds(cx: &mut gpui_kit::TestAppContext) {
        let mut app = Started::new(cx);
        let mut looks = 0;
        app.wait_for("the third look", |_, _| {
            looks += 1;
            looks == 3
        });
        assert_eq!(looks, 3);
    }
}
