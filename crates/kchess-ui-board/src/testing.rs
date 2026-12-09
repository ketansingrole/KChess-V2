//! What the board's tests and the pages' share: the app as a board page needs it, over a
//! scripted core (`Started::scripted`, deterministic: answers come when the test says, on GPUI's
//! executor, with no core built) or a real one (`Started::new`, feature `real-core`, waited for in
//! real time); a page in a window of its own, driven as a person would (`PageWindow`); and the
//! analysis board the pages send games to, keeping what it was asked (`RecordingBoard`).

mod analysis_board;

pub use analysis_board::{Opened, RecordingBoard};

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, ElementId, Entity, InputEvent as _,
    IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, Render, Size,
    Subscription, Task, Window, WindowBounds, WindowHandle, WindowOptions,
};
use kchess_contracts::calls;
use kchess_contracts::types::Assistance;
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_nav::page::PageView;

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
    kchess_ui_data::game_db::init(cx);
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
        let window =
            kchess_ui_app::tests::open_window(cx, Default::default(), |_, cx| cx.new(|_| Blank)).0;
        Started {
            cx: cx.clone(),
            window,
            _core: core,
            _assistance: None,
        }
    }

    /// Open a window holding the view `build` makes, as the app opens one, and return it once
    /// open.
    pub fn open_window<V: Render>(
        &mut self,
        options: WindowOptions,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> (gpui_kit::AnyWindowHandle, Entity<V>) {
        kchess_ui_app::tests::open_window(&mut self.cx, options, build)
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
        let window = self.open_window(Default::default(), move |_, _| shown).0;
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

/// A page in a window of its own, as the shell shows it, in a shell holding only it
/// (`kchess_ui_nav::testing::OnlyPage`), over the scripted core (`Started::scripted`): what a page's
/// tests drive it by, as a person would, and read it by, as a screen reader would.
pub struct PageWindow<V: 'static> {
    pub app: Started,
    pub script: kchess_ui_app::scripted::Script,
    pub window: WindowHandle<gpui_kit::base::Root>,
    pub page: Entity<V>,
    /// The shell, which records the pages opened and the links followed.
    pub shell: Rc<kchess_ui_nav::testing::OnlyPage>,
    /// Each draw first runs what was asked for the next frame, as before a frame in the app.
    next_frame: bool,
}

/// Open a window of `size` (the platform's default without one) holding the page `make` makes.
fn page_window<V: Render>(
    app: &mut Started,
    size: Option<Size<Pixels>>,
    make: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) -> (WindowHandle<gpui_kit::base::Root>, Entity<V>) {
    let options = app.with_window(|_, cx| WindowOptions {
        window_bounds: size
            .map(|size| WindowBounds::Windowed(gpui_kit::Bounds::centered(None, size, cx))),
        ..Default::default()
    });
    let (window, page) = app.open_window(options, |window, cx| cx.new(|cx| make(window, cx)));
    let window = window
        .downcast::<gpui_kit::base::Root>()
        .expect("the window's root");
    (window, page)
}

impl<V: PageView> PageWindow<V> {
    /// The page `make` makes, in a window of `size` of its own, and the shell, holding only it,
    /// set as the app's. Nothing has run yet: the page is not shown (`show`), nor drawn.
    pub fn open(
        mut app: Started,
        script: kchess_ui_app::scripted::Script,
        size: Size<Pixels>,
        make: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
    ) -> PageWindow<V> {
        let (window, page) = page_window(&mut app, Some(size), make);
        let mut opened = PageWindow {
            app,
            script,
            window,
            page: page.clone(),
            shell: Rc::new(kchess_ui_nav::testing::OnlyPage::of(page)),
            next_frame: false,
        };
        opened.set_shell();
        opened
    }

    /// A page made afresh in a new window (of `size`, or the platform's default), as after a
    /// restart, in a new shell in place of the first. Not shown yet.
    pub fn reopen(
        &mut self,
        size: Option<Size<Pixels>>,
        make: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
    ) {
        let (window, page) = page_window(&mut self.app, size, make);
        self.window = window;
        self.page = page.clone();
        self.shell = Rc::new(kchess_ui_nav::testing::OnlyPage::of(page));
        self.set_shell();
    }

    fn set_shell(&mut self) {
        let shell = self.shell.clone();
        self.app
            .with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell)));
    }

    /// The page shown, as the sidebar shows it, and what that started run.
    pub fn show(&mut self) {
        let page = self.page.clone();
        self.in_window(move |window, cx| V::shown(&page, false, window, cx));
    }
}

impl<V: 'static> PageWindow<V> {
    /// Each draw first runs what was asked for the next frame, as before a frame in the app.
    pub fn with_next_frame(mut self) -> PageWindow<V> {
        self.next_frame = true;
        self
    }

    /// Let what was started run.
    pub fn settle(&mut self) {
        self.app.cx().run_until_parked();
    }

    /// Let `time` pass on GPUI's clock, and what it set off run.
    pub fn wait(&mut self, time: Duration) {
        self.app.cx().executor().advance_clock(time);
        self.settle();
    }

    /// The window drawn, once what was started ran, and handed to `read`.
    pub fn drawn<R>(&mut self, read: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.settle();
        let next_frame = self.next_frame;
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                if next_frame {
                    window.simulate_next_frame(cx);
                }
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    /// Work in the page's window, as the shell or another page acts there, then let what it
    /// started run.
    pub fn in_window<R>(&mut self, work: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let result = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| work(window, cx))
            .expect("the window");
        self.settle();
        result
    }

    /// Work on the page, in its window; what it started has not run yet.
    pub fn update<R>(&mut self, work: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R) -> R {
        let page = self.page.clone();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                page.update(cx, |page, cx| work(page, window, cx))
            })
            .expect("the window")
    }

    /// `update`, then let what it started run.
    pub fn on_page<R>(
        &mut self,
        work: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> R {
        let result = self.update(work);
        self.settle();
        result
    }

    pub fn read<R>(&mut self, read: impl FnOnce(&V) -> R) -> R {
        self.read_with(|page, _| read(page))
    }

    /// `read`, with the app to read what the page holds.
    pub fn read_with<R>(&mut self, read: impl FnOnce(&V, &App) -> R) -> R {
        let page = self.page.clone();
        self.app.cx().update(|cx| read(page.read(cx), cx))
    }

    /// The element `id` was drawn, seen or not.
    pub fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    /// The element `id` was drawn where it can be seen.
    pub fn visible(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some_and(|element| element.visible()))
    }

    /// An element named `label` was drawn: what a screen reader would read.
    pub fn shows_label(&mut self, label: &str) -> bool {
        self.drawn(|window, _| window.try_find_by_label(label).is_some())
    }

    /// The accessible name of the element `id`, if it was drawn and has one.
    pub fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| {
            window
                .try_find(id)
                .and_then(|element| element.label().map(str::to_string))
        })
    }

    pub fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.selected()))
    }

    pub fn checked(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.checked()))
    }

    /// Whether the element `id`, which must be drawn, says it is disabled.
    pub fn disabled(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).disabled())
    }

    /// The element `id`, which must be drawn, is not disabled.
    pub fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        self.disabled(id) != Some(true)
    }

    pub fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.settle();
    }

    /// Press where the element named `label` is drawn, as a pointer would: a field, a select or
    /// a menu's item.
    pub fn click_label(&mut self, label: &str) {
        let at = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.drawn(|window, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        });
        self.settle();
    }

    /// Press `key` ("enter", "secondary-a") where the keys are.
    pub fn press(&mut self, key: &str) {
        self.drawn(|window, cx| window.press(key, cx));
        self.settle();
    }

    /// Type `text` where the keys are.
    pub fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        self.settle();
    }

    /// Where square `square` ("e2") is drawn on the board, `white_at_bottom` or turned.
    pub(crate) fn square(&mut self, square: &str, white_at_bottom: bool) -> Point<Pixels> {
        let board = self.drawn(|window, _| window.find("chess-board").bounds());
        let side = board.size.width / 8.;
        let file = f32::from(square.as_bytes()[0] - b'a');
        let rank = f32::from(square.as_bytes()[1] - b'1');
        let (column, row) = if white_at_bottom {
            (file, 7. - rank)
        } else {
            (7. - file, rank)
        };
        board.origin + gpui_kit::point(side * (column + 0.5), side * (row + 0.5))
    }

    /// Click a square of the board, as a pointer would.
    pub fn click_square(&mut self, square: &str, white_at_bottom: bool) {
        let at = self.square(square, white_at_bottom);
        let origin = self.drawn(|window, _| window.find("chess-board").bounds().origin);
        self.drawn(|window, cx| window.click_at("chess-board", at - origin, cx));
        self.settle();
    }

    /// Drag a piece from one square to another.
    pub fn drag_square(&mut self, from: &str, to: &str, white_at_bottom: bool) {
        let (from, to) = (
            self.square(from, white_at_bottom),
            self.square(to, white_at_bottom),
        );
        self.drawn(|window, cx| window.drag(from, to, cx));
        self.settle();
    }

    /// The live Lichess game holds engine help back for `pause`, or lends it.
    pub fn pause(&mut self, pause: Option<crate::live_game::Pause>) {
        self.app.cx().update(|cx| {
            crate::live_game::handle(cx).update(cx, |live, cx| live.set(pause, false, cx))
        });
        self.settle();
    }

    /// The pages the page opened and the links it followed, as the shell recorded them.
    pub fn opened(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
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
