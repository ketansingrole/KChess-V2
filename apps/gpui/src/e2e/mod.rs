//! End-to-end tests of the GPUI app: the whole app (embedded core, models, the workspace window)
//! started in a headless GPUI window over a fresh profile, then driven by clicks and keys as a
//! person would, and checked by what the window shows.
//!
//! Each test gets its own profile (`profile::TEST_DATA_DIR`), the scripted engine from
//! `kchess-core` in place of Stockfish (`kchess-fake-uci` in `search` mode: it always answers
//! `e2e4`), and a stand-in Lichess (`fake_lichess`) that answers only a test that signed in, so
//! nothing leaves the machine.
//!
//! Elements are found by their GPUI `ElementId` among those registered with `.test_support()`
//! (`gpui_kit::test`); `Harness::paths` lists them when a lookup fails.

mod account;
mod analysis;
mod assistance;
mod audit;
mod background;
mod books;
mod broadcasts;
mod chesscom;
mod computer;
mod database;
mod fake_chesscom;
mod fide;
mod history;
mod lichess_engines;
mod lichess_play;
mod live_game;
mod local;
mod memory;
mod notification_centre;
mod online;
mod openings;
mod palette;
mod perf;
mod position_engine;
mod practice;
mod puzzles;
mod review;
#[cfg(target_os = "macos")]
mod screens;
mod settings;
mod shell;
mod social;
mod stability;
mod studies;
mod teams;
mod tournaments;
mod watch;
mod watch_tv;
mod whats_new;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
// The stand-in Lichess every test that signs in talks to, shared with `cargo xtask bench`.
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext, Window,
};
use kchess_standin::lichess as fake_lichess;

/// How long a step may take to show: real time, since the core answers on its own threads. A
/// loaded CI runner took over 10 s for an import (2026.10.15); a passing step never waits this out.
const TIMEOUT: Duration = Duration::from_secs(30);

thread_local! {
    /// Apps a test started again (`Harness::restart`), held until the test's thread ends.
    static KEPT_APPS: std::cell::RefCell<Vec<TestAppContext>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The window sizes the audit and the screenshots look at: the minimum, a small laptop's and the
/// default (`window_state`).
const SIZES: [(f32, f32); 3] = [(640., 620.), (1024., 768.), (1320., 880.)];

/// Draw the window as it is drawn on screen: the next-frame callbacks the platform's frame
/// delivers, then only the views that changed, cached ones reused. (`render_frame` redraws every
/// view, which would hide a view that caching leaves stale.)
/// One frame, which may ask nothing outside the main thread (`slow_calls`).
fn draw(window: &mut Window, cx: &mut App) {
    crate::slow_calls::drawing(|| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
    });
}

/// The app's tests build `kchess-ui-app` with its `test-support` feature, or `call` records nothing
/// and every frame drawn here passes: the check went quiet when `slow_calls` left the app.
#[test]
fn a_frame_that_waits_outside_the_main_thread_fails() {
    let failed = std::panic::catch_unwind(|| {
        crate::slow_calls::drawing(|| crate::slow_calls::call("the system"));
    });
    assert!(failed.is_err());
}

/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(5);

/// The free space every test's disk has (`room::PinnedFreeSpace`), whatever the real one has.
const ROOMY: u64 = 1024 * 1024 * 1024 * 1024;

/// The app, started over its own profile in a headless window.
pub(crate) struct Harness {
    pub cx: TestAppContext,
    pub window: AnyWindowHandle,
    /// Kept by `restart`, removed with the harness.
    profile: Option<tempfile::TempDir>,
    /// Whether this harness made the app (`restart`) rather than `#[gpui_kit::test]`.
    owns_app: bool,
    /// The app has quit already (`restart_while_quitting`): dropping it quits nothing again.
    quit: bool,
}

/// A page's tab by name, as its pills are found: `tab("practice-tabs", Tab::Guess)`.
pub(crate) fn tab<T: crate::pages::PageTab>(tabs: &'static str, tab: T) -> (&'static str, usize) {
    (tabs, tab.index())
}

/// Start keeping the clips played, for [`game_sounds`].
pub(crate) fn hear_sounds(app: &mut Harness) {
    app.cx
        .update(|cx| cx.set_global(crate::sound::Played::default()));
}

/// The game-event clips (a game's end, a berserk, an explosion) played since the last call; the
/// move clips and notifications around them are left out.
pub(crate) fn game_sounds(app: &mut Harness) -> Vec<crate::sound::Sound> {
    use crate::sound::Sound;
    let played = app
        .cx
        .update(|cx| std::mem::take(&mut cx.global_mut::<crate::sound::Played>().0));
    played
        .into_iter()
        .filter(|sound| {
            !matches!(
                sound,
                Sound::Move | Sound::Capture | Sound::LowTime | Sound::GenericNotify
            )
        })
        .collect()
}

impl Harness {
    /// Start the app as `main` does, over a fresh profile.
    pub(crate) fn start(cx: &mut TestAppContext) -> Harness {
        Self::start_with(cx, |_| {})
    }

    /// Start the app after `prepare` has written to the fresh profile (settings, games).
    pub(crate) fn start_with(cx: &mut TestAppContext, prepare: impl FnOnce(&Path)) -> Harness {
        environment();
        let profile = tempfile::tempdir().expect("a temporary profile");
        prepare(profile.path());
        Self::boot(cx.clone(), profile, false)
    }

    /// Start the app signed in to the stand-in Lichess, its first sync over; `game` puts a game
    /// under way there.
    pub(crate) fn signed_in(
        cx: &mut TestAppContext,
        game: bool,
    ) -> (Harness, fake_lichess::Handle) {
        let mut app = Self::start(cx);
        let session = app.connect("Tester", game);
        (app.synced(), session)
    }

    /// Start the app signed in to the stand-in Lichess's showcase account, its first sync over:
    /// ratings in every speed, a rating history and synced games.
    pub(crate) fn signed_in_showcase(cx: &mut TestAppContext) -> (Harness, fake_lichess::Handle) {
        let mut app = Self::start(cx);
        let session = app.connect_with("Showcase", false, |session| session.showcase = true);
        (app.synced(), session)
    }

    /// Connect an account as a person would: the core opens the login page (`opened-urls.txt`,
    /// its test switch) and the "browser" returns with a code.
    pub(crate) fn connect(&mut self, username: &str, game: bool) -> fake_lichess::Handle {
        self.connect_with(username, game, |_| {})
    }

    /// `connect`, with `prepare` setting up what Lichess holds before the app first asks for it
    /// (set after signing in, it could miss the sign-in's own requests).
    pub(crate) fn connect_with(
        &mut self,
        username: &str,
        game: bool,
        prepare: impl FnOnce(&mut fake_lichess::Session),
    ) -> fake_lichess::Handle {
        let (code, session) = fake_lichess::session(username, game);
        prepare(&mut session.lock());
        let opened = self
            .profile
            .as_ref()
            .expect("the profile")
            .path()
            .join("opened-urls.txt");
        // Only this sign-in's login page counts.
        let _ = std::fs::remove_file(&opened);
        // A sign-in asked for while the accounts are busy (an earlier one still syncing) is
        // dropped, as the disabled button would be: Windows CI, slow enough to ask while the first
        // account synced, timed out `switching_accounts_moves_the_event_stream` waiting for it.
        self.wait_for("the accounts to be free for a sign-in", |_, cx| {
            !crate::accounts::handle(cx).read(cx).working()
        });
        self.cx
            .update_window(self.window, |_, window, cx| {
                crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx))
            })
            .expect("the main window is open");
        std::thread::spawn(move || {
            let started = Instant::now();
            while started.elapsed() < TIMEOUT {
                let url = std::fs::read_to_string(&opened).ok().and_then(|text| {
                    let line = text.lines().find(|line| line.contains("/oauth"))?;
                    Some(line.to_string())
                });
                if let Some(url) = url {
                    fake_lichess::return_from_login(&url, &code);
                    return;
                }
                std::thread::sleep(POLL);
            }
        });
        self.wait_for("the account to connect", |_, cx| {
            crate::accounts::handle(cx).read(cx).active(cx).as_deref() == Some(username)
        });
        session
    }

    /// Once the sign-in's sync has ended. A sign-in syncs the account's games, and its "Lichess
    /// games synced" toast covers the window's top right: arriving after a test had cleared the
    /// toasts, it took the click on a team member's Remove button
    /// (`a_leader_removes_a_member_once_confirmed`, when slower calls, recorded by `cargo xtask
    /// calls-corpus`, ended the sync late). A test that watches the sync run connects itself.
    fn synced(mut self) -> Self {
        self.wait_for("the sign-in's sync to end", |_, cx| {
            !crate::accounts::handle(cx).read(cx).working()
        });
        self
    }

    /// Take the computer to be on a network, whatever the machine running the test says.
    pub(crate) fn online(&mut self) {
        self.set_online(true);
    }

    /// Take the computer to be on a network or off it for the rest of the test, whatever the
    /// machine running it says (`network::init` looks at it again every 5 s).
    pub(crate) fn set_online(&mut self, online: bool) {
        self.cx.update(|cx| {
            let network = cx.global::<crate::network::NetworkHandle>().0.clone();
            network.update(cx, |network, cx| {
                network.pin(online);
                cx.notify();
            });
        });
    }

    /// Take the system to say `host` about the microphone for the rest of the test, whatever the
    /// machine running it says (`microphone::Host::TEST` until then). Settings reads it again
    /// when Voice input is shown.
    pub(crate) fn set_microphone(&mut self, host: kchess_ui_board::microphone::Host) {
        self.cx
            .update(|cx| cx.set_global(kchess_ui_board::microphone::Pinned(host)));
    }

    /// Quit the app as a person would (its saves flushed, the core closed), then start it again
    /// over the same profile.
    pub(crate) fn restart(mut self) -> Harness {
        let profile = self.profile.take().expect("the profile");
        let cx = self.cx.new_app();
        drop(self);
        Self::boot(cx, profile, true)
    }

    /// `restart`, running `meanwhile` once the quit has asked for its saves and before they are
    /// waited for: what lands while the app quits (a read that answers late).
    pub(crate) fn restart_while_quitting(
        mut self,
        meanwhile: impl FnOnce(&mut Harness),
    ) -> Harness {
        let quit = self.cx.update(crate::quit::quit);
        meanwhile(&mut self);
        self.cx.foreground_executor().block_test(quit);
        self.quit = true;
        self.restart()
    }

    fn boot(mut cx: TestAppContext, profile: tempfile::TempDir, owns_app: bool) -> Harness {
        crate::profile::TEST_DATA_DIR.set(Some(profile.path().to_path_buf()));
        // The core answers on its Tokio threads; the test waits for them in real time.
        cx.executor().allow_parking();
        let dir = profile.path().to_path_buf();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::menu::init(cx);
            crate::notifications::init(cx);
            // Dialogs and popovers appear at rest: their entrance runs on the real clock, so a
            // click could otherwise land on a dialog still sliding in and be lost (seen once
            // dependencies were optimized and the tests outran the 250 ms slide).
            cx.set_reduce_motion(true);
            // A download asks first when the disk would be left almost full (`room`), and the
            // disk is the one running the tests: one filled by a build made
            // `the_broadcast_games_are_downloaded_and_listed` wait for that question until it
            // timed out. Every test has room, then, unless it pins less.
            cx.set_global(kchess_ui_board::room::PinnedFreeSpace(ROOMY));
        });
        // A restart opens the profile in the same process, where the earlier core may still be
        // letting it go (quit waits for it only so long); a relaunched app is a new process.
        let started = Instant::now();
        loop {
            match cx.update(|cx| crate::core::start(dir.clone(), cx)) {
                Ok(()) => break,
                Err(cause)
                    if owns_app
                        && cause.contains("already running")
                        && started.elapsed() < TIMEOUT =>
                {
                    std::thread::sleep(POLL * 10)
                }
                Err(cause) => panic!("the core opens the profile: {cause:?}"),
            }
        }
        cx.update(crate::startup::start);
        cx.run_until_parked();
        let window = cx
            .update(|cx| cx.windows().first().copied())
            .expect("the main window opened");
        // In front, as a launched app's window is: menu shortcuts act on the active window.
        cx.update_window(window, |_, window, _| window.activate_window())
            .expect("the main window is open");
        let mut harness = Harness {
            cx,
            window,
            profile: Some(profile),
            owns_app,
            quit: false,
        };
        // Every test runs on a network, as the fixtures stand in for it: on a runner without a
        // route out, the app read the machine as offline (`e2e::shell::the_app_starts_on_home`
        // found Connect Lichess disabled).
        harness.online();
        harness.find("settings");
        harness
    }

    /// Let time pass as it would for a running app: the core's threads in real time, and the
    /// app's own timers (a save 400 ms after a change, animations) on GPUI's test clock.
    fn tick(&mut self) {
        std::thread::sleep(POLL);
        self.cx.executor().advance_clock(POLL);
        self.cx.run_until_parked();
    }

    /// One look while settling: real time passes, for the core's threads to answer, only while
    /// the app waits on one of its calls. A page at rest waits on none, and sleeping through
    /// every look of every settle was 96% of the layout audit's time (17.7 s → 0.7 s alone).
    fn settle_tick(&mut self) {
        let waiting = self
            .cx
            .read(|cx| cx.global::<crate::core::AppCore>().bridge.waiting());
        if waiting > 0 {
            std::thread::sleep(POLL);
        }
        self.cx.executor().advance_clock(POLL);
        self.cx.run_until_parked();
    }

    /// Let the page come to rest: at least 20 looks, then until its controls hold still for 10.
    /// A fixed number of looks measured a page loading on a loaded machine and loaded on a quiet
    /// one, so a layout check saw a different page from run to run. A call still unanswered does
    /// not hold it: a page may keep one open on purpose (a seek on a server that never answers
    /// waited out the whole timeout).
    pub(crate) fn settle(&mut self) {
        let layout = |app: &mut Harness| {
            app.with_window(|window, _| {
                window
                    .elements()
                    .iter()
                    .map(ElementSnapshot::bounds)
                    .collect::<Vec<_>>()
            })
        };
        for _ in 0..20 {
            self.settle_tick();
        }
        let started = Instant::now();
        let mut last = layout(self);
        let mut still = 0;
        while still < 10 && started.elapsed() < TIMEOUT {
            self.settle_tick();
            let now = layout(self);
            still = if now == last { still + 1 } else { 0 };
            last = now;
        }
    }

    /// Run `f` on the window after a fresh frame.
    pub(crate) fn with_window<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window, |_, window, cx| {
                draw(window, cx);
                f(window, cx)
            })
            .expect("the main window is open")
    }

    /// Drop a file named `name` holding `text` on the window, as Finder or Explorer would; the
    /// folder holding it lasts as long as what this returns.
    pub(crate) fn drop_file(&mut self, name: &str, text: &[u8]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(name);
        std::fs::write(&path, text).expect("the file");
        self.with_window(|window, cx| {
            let paths = gpui_kit::ExternalPaths(std::iter::once(path).collect());
            crate::links::open_dropped(&paths, window, cx);
        });
        folder
    }

    /// Wait, in real time, until `ready` holds for a fresh frame; `what` names it on failure.
    pub(crate) fn wait_for(
        &mut self,
        what: &str,
        ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        self.wait(what, ready, |_, _| String::new(), false);
    }

    /// `wait_for`, its failure also saying what `explain` reads of the app then: for a wait
    /// that timed out on one platform's CI only, where the elements alone did not say why.
    pub(crate) fn wait_for_explained(
        &mut self,
        what: &str,
        ready: impl FnMut(&mut Window, &mut App) -> bool,
        explain: impl FnMut(&mut Window, &mut App) -> String,
    ) {
        self.wait(what, ready, explain, false);
    }

    /// `wait_for`, with GPUI's test clock kept up with real time: for a page whose clock reads
    /// real time but redraws on a timer (a game clock's tick). `tick` moves the test clock 5 ms a
    /// look, so under load it falls far behind: a 100 ms tick came seconds apart, a clock skipped
    /// the second a test waited for, and a low-time warning came late or never.
    pub(crate) fn wait_for_in_real_time(
        &mut self,
        what: &str,
        ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        self.wait(what, ready, |_, _| String::new(), true);
    }

    fn wait(
        &mut self,
        what: &str,
        mut ready: impl FnMut(&mut Window, &mut App) -> bool,
        mut explain: impl FnMut(&mut Window, &mut App) -> String,
        real_time: bool,
    ) {
        let started = Instant::now();
        let mut last = started;
        loop {
            if self.with_window(&mut ready) {
                return;
            }
            if started.elapsed() > TIMEOUT {
                let state = self.with_window(&mut explain);
                let state = if state.is_empty() {
                    state
                } else {
                    format!(" ({state})")
                };
                let paths = self.paths();
                panic!(
                    "timed out after {TIMEOUT:?} waiting for {what}{state}. Registered: {paths}"
                );
            }
            if real_time {
                std::thread::sleep(POLL);
                let now = Instant::now();
                self.cx.executor().advance_clock(now - last);
                last = now;
                self.cx.run_until_parked();
            } else {
                self.tick();
            }
        }
    }

    /// Wait until the app has shown a system notification `matches` takes, and return the latest
    /// such. The system's notifications are drawn by the app on Windows and Linux alone.
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn wait_for_notification(
        &mut self,
        what: &str,
        matches: impl FnMut(&gpui_kit::SystemNotification) -> bool,
    ) -> gpui_kit::SystemNotification {
        self.wait_for_notification_after(what, 0, matches)
    }

    /// `wait_for_notification` among those shown after the first `seen`: one shown again after
    /// an action, not its earlier showing.
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn wait_for_notification_after(
        &mut self,
        what: &str,
        seen: usize,
        mut matches: impl FnMut(&gpui_kit::SystemNotification) -> bool,
    ) -> gpui_kit::SystemNotification {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            let shown = self.cx.shown_system_notifications();
            let mut fresh = shown.into_iter().skip(seen).rev();
            if let Some(found) = fresh.find(|shown| matches(shown)) {
                return found;
            }
            if started.elapsed() > TIMEOUT {
                panic!("timed out after {TIMEOUT:?} waiting for {what}");
            }
            self.tick();
        }
    }

    /// Wait until the app has asked where to save a file (the system's save dialog).
    pub(crate) fn wait_for_save_dialog(&mut self) {
        self.wait_for_prompt("save dialog", |cx| cx.did_prompt_for_new_path());
    }

    /// Wait until the app has asked which files to open (the system's open dialog).
    pub(crate) fn wait_for_open_dialog(&mut self) {
        self.wait_for_prompt("open dialog", |cx| cx.did_prompt_for_paths());
    }

    fn wait_for_prompt(&mut self, what: &str, asked: impl Fn(&mut TestAppContext) -> bool) {
        let started = Instant::now();
        while !asked(&mut self.cx) {
            assert!(started.elapsed() < TIMEOUT, "no {what} opened");
            self.tick();
        }
    }

    /// Type `text` into the dialog's field labelled `label`, in place of what it holds, once the
    /// dialog has stopped moving.
    pub(crate) fn fill_in_dialog(&mut self, label: &str, text: &str) {
        use gpui_kit::test::TestQueryExt as _;
        let mut last = None;
        self.wait_for(&format!("{label:?} to stop moving"), |window, _| {
            let bounds = window.try_find_by_label(label).map(|input| input.bounds());
            let still = bounds.is_some() && bounds == last;
            last = bounds;
            still
        });
        self.click_label(label);
        self.press("secondary-a");
        self.type_text(text);
    }

    /// Wait until `page` is shown. A page can open after Quick Pick has closed: the analysis
    /// board opens only once it has read the session it was left with, an answer from the core's
    /// thread, so a check right after the palette closed saw the page before (2026.11.11).
    pub(crate) fn wait_for_page(&mut self, page: crate::pages::Page) {
        self.wait_for(&format!("the {page:?} page"), |_, cx| {
            crate::shell::current_page(cx) == Some(page)
        });
    }

    /// Wait until the element is shown, then return it.
    pub(crate) fn find(&mut self, id: impl Into<ElementId>) -> ElementSnapshot {
        let id = id.into();
        let mut found = None;
        self.wait_for(&format!("{id:?}"), |window, _| {
            found = window.try_find(id.clone()).filter(ElementSnapshot::visible);
            found.is_some()
        });
        found.expect("found")
    }

    /// Wait until the element is shown, has stopped moving (a dialog slides in) and takes clicks,
    /// as a person's click would wait for it. A control is disabled until the core answers what
    /// it needs (the engine switch, until the engine's status is known): clicked at once on a
    /// loaded machine, the click did nothing and `the_engine_can_be_switched_off_and_on` failed
    /// (Stress, 2026-11-11, and here under 48 threads, 2026-11-17).
    fn settled(&mut self, id: &ElementId) -> ElementSnapshot {
        let mut last = None;
        let mut found = None;
        self.wait_for(
            &format!("{id:?} to stop moving and take clicks"),
            |window, _| {
                found = window.try_find(id.clone()).filter(ElementSnapshot::visible);
                let bounds = found.as_ref().map(ElementSnapshot::bounds);
                let still = bounds.is_some() && bounds == last;
                last = bounds;
                still
                    && found
                        .as_ref()
                        .is_some_and(|found| found.disabled() != Some(true))
            },
        );
        found.expect("found")
    }

    /// Whether the control takes clicks: kit controls report only being disabled.
    pub(crate) fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        self.find(id).disabled() != Some(true)
    }

    /// Whether the element is in the current frame.
    pub(crate) fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.with_window(|window, _| window.try_find(id).is_some_and(|e| e.visible()))
    }

    /// Wait until the element is no longer shown, as a dialog that closes on the core's answer.
    pub(crate) fn wait_gone(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.wait_for(&format!("{id:?} to go"), |window, _| {
            !window.try_find(id.clone()).is_some_and(|e| e.visible())
        });
    }

    /// Click the element once it is shown.
    pub(crate) fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.settled(&id);
        self.with_window(|window, cx| window.click(id, cx));
        self.cx.run_until_parked();
    }

    /// Open a page from the sidebar by its label ("Play with computer"), once no dialog covers it.
    /// A dialog waiting on the core (naming a study) stays up until the core answers; a click on
    /// the sidebar under it landed on the dialog's overlay, so the page never opened, and Linux CI
    /// timed out in `studies_are_found_by_name` (2026.11.10).
    pub(crate) fn open(&mut self, label: &str) {
        self.wait_for("the dialog to close", |window, cx| {
            use gpui_kit::component::WindowExt as _;
            !window.has_active_dialog(cx)
        });
        let (group, row) = crate::shell::nav_groups()
            .iter()
            .enumerate()
            .find_map(|(group, (_, pages))| {
                let row = pages.iter().position(|page| page.info().label == label)?;
                Some((group, row))
            })
            .unwrap_or_else(|| panic!("no sidebar page {label:?}"));
        self.click(format!("{group}-{row}"));
    }

    /// Click the element with this accessible name, for elements whose ID is generated (inputs).
    pub(crate) fn click_label(&mut self, label: &str) {
        let mut target = None;
        self.wait_for(&format!("an element named {label:?}"), |window, _| {
            target = window
                .try_find_by_label(label)
                .filter(ElementSnapshot::visible);
            target.is_some()
        });
        self.click_point(target.expect("found").bounds().center());
    }

    /// Press and release at a point of the window, whatever lies there.
    pub(crate) fn click_point(&mut self, position: Point<Pixels>) {
        self.with_window(|window, cx| {
            for event in [
                MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input(),
                MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .to_platform_input(),
            ] {
                window.dispatch_event(event, cx);
                draw(window, cx);
            }
        });
        self.cx.run_until_parked();
    }

    /// Move the pointer to a point of the window, no button held: what a hover reacts to.
    pub(crate) fn move_mouse(&mut self, position: Point<Pixels>) {
        self.with_window(|window, cx| {
            let event = gpui_kit::MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }
            .to_platform_input();
            window.dispatch_event(event, cx);
            draw(window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Turn the wheel at a point of the window by `delta` (negative scrolls down).
    pub(crate) fn scroll_point(&mut self, position: Point<Pixels>, delta: Pixels) {
        self.scroll_phase(position, delta, gpui_kit::TouchPhase::Moved);
    }

    /// A trackpad swipe as macOS sends it, a second after the last: the finger down at `start`,
    /// then a move by each of `deltas` at `over`, where the pointer has gone.
    pub(crate) fn swipe(&mut self, start: Point<Pixels>, over: Point<Pixels>, deltas: &[Pixels]) {
        use gpui_kit::{TouchPhase, px};
        self.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(1));
        self.scroll_phase(start, px(0.), TouchPhase::Started);
        for &delta in deltas {
            self.scroll_phase(over, delta, TouchPhase::Moved);
        }
    }

    fn scroll_phase(
        &mut self,
        position: Point<Pixels>,
        delta: Pixels,
        phase: gpui_kit::TouchPhase,
    ) {
        self.with_window(|window, cx| {
            use gpui_kit::{ScrollDelta, ScrollEvent, point, px};
            let event = ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), delta)),
                modifiers: Modifiers::default(),
                touch_phase: phase,
                source: Default::default(),
            }
            .to_platform_input();
            window.dispatch_event(event, cx);
            draw(window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Double-click at a point of the window, as the platform sends it: a press and release, then
    /// a second of each counted as the second click.
    pub(crate) fn double_click_point(&mut self, position: Point<Pixels>) {
        self.with_window(|window, cx| {
            for click_count in [1, 2] {
                for event in [
                    MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count,
                    }
                    .to_platform_input(),
                ] {
                    window.dispatch_event(event, cx);
                    draw(window, cx);
                }
            }
        });
        self.cx.run_until_parked();
    }

    /// Where a square ("e2") is in the window, wherever the board's orientation puts it.
    fn square(&mut self, square: &str, white_at_bottom: bool) -> Point<Pixels> {
        let board = self.find("chess-board").bounds();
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

    /// Click a square of the board ("e2").
    pub(crate) fn click_square(&mut self, square: &str, white_at_bottom: bool) {
        let offset =
            self.square(square, white_at_bottom) - self.find("chess-board").bounds().origin;
        self.with_window(|window, cx| window.click_at("chess-board", offset, cx));
        self.cx.run_until_parked();
    }

    /// Drag a piece from one square to another.
    pub(crate) fn drag_square(&mut self, from: &str, to: &str, white_at_bottom: bool) {
        let (from, to) = (
            self.square(from, white_at_bottom),
            self.square(to, white_at_bottom),
        );
        self.with_window(|window, cx| window.drag(from, to, cx));
        self.cx.run_until_parked();
    }

    /// Wait until the move list shows exactly these moves.
    pub(crate) fn wait_for_moves(&mut self, expected: &[&str]) {
        let started = Instant::now();
        loop {
            let shown = self.moves();
            if shown == expected {
                return;
            }
            if started.elapsed() >= TIMEOUT {
                let paths = self.paths();
                panic!("the moves stayed {shown:?}, expected {expected:?}. Registered: {paths}");
            }
            self.tick();
        }
    }

    /// The side to move, as the board tells a screen reader: "White" or "Black".
    pub(crate) fn side_to_move(&mut self) -> &'static str {
        let description = self
            .find("chess-board")
            .description()
            .unwrap_or_default()
            .to_string();
        if description.ends_with("Black to move") {
            "Black"
        } else {
            assert!(description.ends_with("White to move"), "{description:?}");
            "White"
        }
    }

    /// The status banner's title, once one is shown.
    pub(crate) fn status(&mut self) -> String {
        let banner = self.find("status-banner");
        banner.label().unwrap_or_default().to_string()
    }

    /// The moves in the game's move list, in order.
    pub(crate) fn moves(&mut self) -> Vec<String> {
        self.with_window(|window, _| {
            (0usize..)
                .map_while(|index| window.try_find(("move", index)))
                .filter_map(|cell| cell.label().map(str::to_string))
                .collect()
        })
    }

    /// Press a key, as GPUI parses it ("escape", "secondary-,").
    pub(crate) fn press(&mut self, key: &str) {
        self.with_window(|window, cx| window.press(key, cx));
        self.cx.run_until_parked();
    }

    /// Press Tab until the board has the keys, as a keyboard reaches it.
    pub(crate) fn tab_to_board(&mut self) {
        for _ in 0..200 {
            if self.find("chess-board").focused() == Some(true) {
                return;
            }
            self.with_window(|window, cx| window.focus_next(cx));
        }
        panic!("Tab never reached the board");
    }

    /// The accessible name of a board's square ("e4").
    pub(crate) fn square_name(&mut self, square: &str) -> String {
        let square: shakmaty::Square = square.parse().expect("a square");
        self.find(("square", usize::from(square)))
            .label()
            .unwrap_or_default()
            .to_string()
    }

    /// Whether the board shown has White at the bottom, as its squares are drawn.
    pub(crate) fn white_at_bottom(&mut self) -> bool {
        let a1 = self.find(("square", 0usize)).bounds();
        let h8 = self.find(("square", 63usize)).bounds();
        a1.origin.y > h8.origin.y
    }

    /// Type text into the focused input.
    pub(crate) fn type_text(&mut self, text: &str) {
        self.with_window(|window, cx| window.input(text, cx));
        self.cx.run_until_parked();
    }

    /// Every registered element path, for failure messages.
    pub(crate) fn paths(&mut self) -> String {
        self.cx
            .update_window(self.window, |_, window, _| {
                gpui_kit::base::test_support::registered_paths(window)
            })
            .unwrap_or_default()
    }

    /// The settings as the core has them (the app saves a change after 400 ms).
    pub(crate) fn saved_settings(&mut self) -> serde_json::Value {
        serde_json::to_value(self.request(kchess_contracts::calls::DesktopSettings {}))
            .expect("the settings as JSON")
    }

    /// A typed core call, waited for: the core answers on its own threads.
    pub(crate) fn request<C: kchess_contracts::calls::CoreCall + Send + 'static>(
        &mut self,
        call: C,
    ) -> C::Answer
    where
        C::Answer: Send,
    {
        let core = self
            .cx
            .update(|cx| cx.global::<crate::core::AppCore>().bridge.clone());
        core.request_now(call)
            .unwrap_or_else(|cause| panic!("{}: {}", C::METHOD, cause.message))
    }

    /// Check that `holds` stays true on every frame for a while (120 looks), as answers held back
    /// arrive: a state shown for a frame and then covered again by a later read still fails.
    pub(crate) fn holds_for_a_while(
        &mut self,
        what: &str,
        mut holds: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        let mut frames = 0;
        let mut broke = false;
        self.wait_for(what, |window, cx| {
            broke |= !holds(window, cx);
            frames += 1;
            broke || frames > 120
        });
        assert!(
            !broke,
            "{what}: an earlier answer was shown over a later one"
        );
    }

    /// Hold back the answers to the calls of `C` the app sends until `stop_holding`: they reach
    /// it once released, after the answers to later calls, as a loaded machine can deliver them.
    pub(crate) fn hold_answers<C: kchess_contracts::calls::CoreCall>(
        &mut self,
    ) -> kchess_ui_app::core::HeldAnswers {
        self.cx
            .update(|cx| cx.global::<crate::core::AppCore>().bridge.hold(C::METHOD))
    }

    /// What the core reports when another window wrote `areas` of the profile (that window's
    /// write itself is the test's to make, with `request`).
    pub(crate) fn changed_elsewhere(&mut self, areas: &[kchess_contracts::types::ProfileArea]) {
        use crate::core::{AppCore, ClientEvent, CoreEvent};
        let areas = areas.to_vec();
        self.cx.update(|cx| {
            let core = cx.global::<AppCore>().clone();
            let change = kchess_contracts::types::ProfileChange {
                areas,
                origin: core.bridge.connection() + 1,
            };
            core.events.update(cx, |_, cx| {
                cx.emit(ClientEvent::Event(CoreEvent::ProfileChanged(change)))
            });
        });
    }

    /// Wait until the core has saved `key` as `value`.
    pub(crate) fn wait_for_saved(&mut self, key: &str, value: serde_json::Value) {
        self.wait_for_core(key, value, Self::saved_settings);
    }

    /// Wait until the core keeps the view preference as `expected` (`None`: forgotten).
    pub(crate) fn wait_for_view_preference(&mut self, expected: crate::prefs::ViewPreference) {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            let saved = self.request(kchess_contracts::calls::ViewPreferences {});
            let kept = expected.current(&saved);
            if kept == expected {
                return;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "{} stayed {kept:?} instead of {expected:?}",
                expected.key()
            );
            self.tick();
        }
    }

    fn wait_for_core(
        &mut self,
        key: &str,
        value: serde_json::Value,
        read: impl Fn(&mut Self) -> serde_json::Value,
    ) {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            let saved = read(self);
            if saved[key] == value {
                return;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "{key} stayed {} instead of {value}",
                saved[key]
            );
            self.tick();
        }
    }

    /// Close the main window as its close button does, and wait until it has gone.
    pub(crate) fn close_window(&mut self) {
        let window = self.window;
        self.cx.update(|cx| crate::menu::close_window(window, cx));
        self.wait_for_app("the window to close", |cx| cx.windows().is_empty());
    }

    /// `wait_for` for an app that may have no window (running in the background): `ready`
    /// reads the app alone.
    pub(crate) fn wait_for_app(&mut self, what: &str, mut ready: impl FnMut(&mut App) -> bool) {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.cx.update(&mut ready) {
                return;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out after {TIMEOUT:?} waiting for {what}"
            );
            self.tick();
        }
    }

    /// Wait for the main window to open again (from the tray, a notification), and drive it
    /// from now on.
    pub(crate) fn adopt_window(&mut self) {
        self.wait_for_app("the window to open again", |cx| !cx.windows().is_empty());
        self.window = self
            .cx
            .update(|cx| cx.windows().first().copied())
            .expect("the main window");
        self.find("settings");
    }

    /// Open a category of Settings from its dialog's list ("Sound").
    pub(crate) fn open_settings(&mut self, label: &str) {
        if !self.shows(SETTINGS_SHOWN) {
            self.click("settings");
        }
        use crate::pages::settings::{Section, SectionGroup};
        let section = Section::ALL
            .into_iter()
            .find(|section| section.label() == label)
            .unwrap_or_else(|| panic!("no Settings category {label:?}"));
        // A block for each group of categories, numbered from 1.
        let group = section.group();
        let block = 1 + SectionGroup::ALL
            .iter()
            .position(|shown| *shown == group)
            .expect("its group");
        let row = group
            .sections()
            .position(|shown| shown == section)
            .expect("its row");
        self.click(format!("s{block}-{row}"));
    }
}

/// Settings' dialog, shown while Settings is open.
pub(crate) const SETTINGS_SHOWN: &str = "settings-dialog";

impl Drop for Harness {
    fn drop(&mut self) {
        // Saves are flushed and the core closed as at quit, before the profile is removed.
        if !self.quit {
            let quit = self.cx.update(crate::quit::quit);
            self.cx.foreground_executor().block_test(quit);
        }
        if self.owns_app {
            // `#[gpui_kit::test]` drains the shared scheduler after the test, which runs this
            // app's tasks too: they need it alive until the test's thread ends.
            KEPT_APPS.with_borrow_mut(|kept| kept.push(self.cx.clone()));
        }
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

/// The process-wide switches every test shares: the same values for all, set once
/// (`kchess_host::env`, which the app and its embedded core read in place of the environment).
fn environment() {
    use kchess_host::env::set;
    // The pages, as the app registers them as it starts: the screenshots' apps, started without
    // a `Harness`, panicked at their first page without them.
    crate::pages::register_pages();
    static SET: OnceLock<()> = OnceLock::new();
    SET.get_or_init(|| {
        let engine = engine();
        fake_lichess::grant_every_scope(&kchess_core_lichess::lichess::oauth::OAUTH_SCOPES);
        let lichess =
            kchess_host::env::var("KCHESS_E2E_LICHESS").unwrap_or_else(fake_lichess::base);
        set("KCHESS_CORE_MODE", "embedded");
        // The scripted engine in its `search` mode, which a copy's name chooses.
        set("KCHESS_ENGINE_PATH", &engine);
        // Never a Fairy-Stockfish this checkout built: the scripted engine stands in for it.
        set("KCHESS_VARIANT_ENGINE_PATH", &engine);
        // The core's test switch: credentials in a key file in the profile, never the OS
        // credential store, and the test Lichess origin below honoured.
        set("KCHESS_STORE_DEBUG", "1");
        // Online features fail fast and offline, unless the test signed in.
        set("KCHESS_TEST_LICHESS_BASE", lichess);
        // Chess.com is a stand-in too: `e2e…` players exist, nobody else does.
        set("KCHESS_TEST_CHESSCOM_BASE", fake_chesscom::base());
        // A voice model that cannot be had: never the real download, and voice fails at once.
        set("KCHESS_TEST_VOICE_ARCHIVE", "/nonexistent/voice-model.zip");
        set("KCHESS_TEST_VOICE_NAME", "no-model");
        set("KCHESS_TEST_VOICE_SHA256", "0");
        // No update feed from the shell the tests run in: Settings → Updates shows one state
        // everywhere.
        kchess_host::env::unset("KCHESS_UPDATE_FEED");
    });
}

/// The scripted engine (`kchess-fake-uci`, built once per test run), as the copy
/// `engine-search` beside it, which the engine reads its mode from.
fn engine() -> PathBuf {
    let fake = kchess_testkit::build::workspace_binary("kchess-core", "kchess-fake-uci")
        .expect("the scripted engine builds");
    let copy = fake
        .path()
        .with_file_name(format!("engine-search{}", std::env::consts::EXE_SUFFIX));
    // Under the build lock: no other test's build replaces the engine while this one copies it.
    fake.copy_to(&copy).expect("copy the scripted engine");
    copy
}
