//! The app as these modules' tests need it, with no board: a core of the test's own, real
//! (`Started::new`, waited for in real time) or scripted (`Started::scripted`, answered when the
//! test says), Settings and the game databases, as the app starts them beside its core, and a
//! window to work in.

use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, IntoElement, Render, TestAppContext, Window,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_app::tests::TestCore;

pub(crate) struct Started {
    cx: TestAppContext,
    window: AnyWindowHandle,
    /// The real core's profile, removed with the app; `None` on a scripted core.
    core: Option<TestCore>,
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
    }
}

impl Started {
    /// Over a scripted core: every call fails until the test scripts its answer.
    pub(crate) fn scripted(cx: &mut TestAppContext) -> (Started, Script) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            let script = kchess_ui_app::scripted::start(cx);
            kchess_ui_app::settings::init_for_tests(cx);
            crate::game_db::init(cx);
            script
        });
        let started = Started::open(cx, None);
        started.cx.run_until_parked();
        (started, script)
    }

    /// Over a real core.
    pub(crate) fn new(cx: &mut TestAppContext) -> Started {
        Started::with_lichess(cx, None)
    }

    /// `new`, with the core's Lichess at `origin` (a local stand-in, `kchess_testkit::Server`).
    pub(crate) fn with_lichess(cx: &mut TestAppContext, origin: Option<String>) -> Started {
        // The core answers on its Tokio threads; the test waits for them in real time.
        cx.executor().allow_parking();
        let core = cx.update(|cx| {
            gpui_kit::init(cx);
            let core = kchess_ui_app::tests::start_core_delivering(cx, origin);
            kchess_ui_app::settings::init_for_tests(cx);
            crate::game_db::init(cx);
            core
        });
        Started::open(cx, Some(core))
    }

    fn open(cx: &mut TestAppContext, core: Option<TestCore>) -> Started {
        let window = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Blank))
                .expect("a window")
                .0
        });
        Started {
            cx: cx.clone(),
            window,
            core,
        }
    }

    /// Work in the window.
    pub(crate) fn with_window<R>(&mut self, work: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx
            .update_window(self.window, |_, window, cx| work(window, cx))
            .expect("the window")
    }

    /// Wait up to 30 s until `ready` holds; `what` names it on failure. A real core answers on
    /// its own threads, so the test looks again every 5 ms of real time; over a scripted core
    /// only GPUI's clock moves.
    pub(crate) fn wait_for(
        &mut self,
        what: &str,
        mut ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        const POLL: Duration = Duration::from_millis(5);
        const LIMIT: Duration = Duration::from_secs(30);
        let started = Instant::now();
        while !self.with_window(&mut ready) {
            assert!(
                started.elapsed() < LIMIT,
                "timed out after {LIMIT:?} waiting for {what}"
            );
            if self.core.is_some() {
                std::thread::sleep(POLL);
            }
            self.cx.executor().advance_clock(POLL);
            self.cx.run_until_parked();
        }
    }

    /// The test's app, to run its tasks or read its state.
    pub(crate) fn cx(&mut self) -> &mut TestAppContext {
        &mut self.cx
    }
}
