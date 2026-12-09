//! Settings over a scripted core, in a shell holding only it: switches, choices and resets
//! changing the settings, AI and About, Storage's downloads and sizes, the engine and voice
//! history read again as the profile changes, the notification test, and what the page shows
//! without the app's updater. The app's end-to-end tests (`apps/gpui/src/e2e/settings.rs`) drive
//! what needs the whole app: the dialog Settings opens in, ⌘K, saving through a real core, a
//! restart, Undo's notice and the updater.

// Named, not `super::*`: that would bring in GPUI's own `test` attribute.
use super::appearance::theme_list;
use super::{OPTION_GAP, OPTION_MIN, columns};
use gpui_kit::px;
use kchess_contracts::types::AppTheme;
use serde_json::json;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Appearance, DatabaseInfo, DatabaseSource, EngineManaged, EngineStatus, LichessServer,
    ProfileArea, PromotionMode, TablebaseStatus, VoiceAttempt, VoiceAttemptInput, VoiceOutcome,
    VoiceSource, VoiceWord,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::testing::OnlyPage;

use super::{Section, SettingsPage};

mod accounts;
mod choices;
mod engine;
mod files;
mod storage;
mod voice;

/// Room on the disk for any download (`kchess_ui_data::room`): no test asks first.
const ROOMY: u64 = 500 * 1024 * 1024 * 1024;

/// What the tablebases take in all: 938 MB.
const TABLEBASE_BYTES: u64 = 938 * 1024 * 1024;

fn engine_status(bundled: bool) -> EngineStatus {
    EngineStatus {
        ready: true,
        path: String::new(),
        bundled,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: Some("stockfish".into()),
    }
}

/// The endgame tablebases with `bytes` of them on disk.
fn tablebases(bytes: u64) -> TablebaseStatus {
    TablebaseStatus {
        installed: false,
        files: u32::from(bytes > 0) * 4,
        total_files: 290,
        bytes,
        total_bytes: TABLEBASE_BYTES,
        pieces: 5,
        busy: false,
    }
}

fn voice_model(installed: bool) -> kchess_contracts::voice::Status {
    kchess_contracts::voice::Status {
        installed,
        bytes: 0,
        busy: false,
        progress: None,
    }
}

/// The core as the page needs it: a ready bundled engine, the disk's free space and the
/// profile's size, nothing left by the Electron app, no tablebases, voice model or voice
/// history, ChatGPT not connected, and the Lichess server's build.
fn script_core(script: &Script) {
    script
        .answer::<calls::EngineStatus>(engine_status(true))
        .answer::<calls::FreeSpace>(Some(ROOMY))
        .answer::<calls::ProfileSize>(1024 * 1024)
        .answer::<calls::LeftoverSize>(0)
        .answer::<calls::TablebaseStatus>(tablebases(0))
        .answer::<calls::VoiceModelStatus>(voice_model(false))
        .answer::<calls::VoiceHistory>(Vec::new())
        .answer::<calls::AiStatus>(Default::default())
        .answer::<calls::LichessServer>(LichessServer {
            date: "2026-11-30T16:36:04Z".into(),
            commit: "090c812efcf2f14104c60b7655ce7140c32ede25".into(),
        })
        .answer::<calls::RecordNotification>(Vec::new())
        .answer::<calls::LoadData>(app_data(Vec::new()))
        .answer::<calls::Usage>(Default::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::LoginChecks>(Vec::new());
}

/// A Lichess account, connected or only tracked.
fn account(username: &str, connected: bool) -> kchess_contracts::types::Account {
    kchess_contracts::types::Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

/// What `loadData` answers: these accounts, and the core's settings as a new profile has them.
fn app_data(accounts: Vec<kchess_contracts::types::Account>) -> kchess_contracts::types::AppData {
    kchess_contracts::types::AppData {
        settings: kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core,
        accounts,
        game_count: 0,
    }
}

struct Settings {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<SettingsPage>,
    shell: Rc<OnlyPage>,
}

/// `open_with`, as `script_core` answers.
fn open(cx: &mut gpui_kit::TestAppContext) -> Settings {
    open_with(cx, |_| {})
}

/// The page in a window of its own, in a shell holding only it, over a scripted core that
/// answers as `script_core` does and then as `change` says. Drawn, with nothing of the app's
/// own (`host`): no updater and no tray icon.
fn open_with(cx: &mut gpui_kit::TestAppContext, change: impl FnOnce(&Script)) -> Settings {
    let (mut app, script) = Started::scripted(cx);
    script_core(&script);
    change(&script);
    let options = app.with_window(|_, cx| {
        // What the app starts beside its pages that this page reads.
        kchess_ui_app::reviews::init(cx);
        kchess_ui_app::lichess_engines::init(cx);
        kchess_ui_board::ai::init(cx);
        kchess_ui_data::puzzle_db::init(cx);
        cx.set_global(kchess_ui_data::room::PinnedFreeSpace(ROOMY));
        // The game databases as now scripted: they were read before the script said.
        let databases = cx
            .global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .clone();
        databases.update(cx, |databases, cx| databases.refresh(cx));
        // The accounts as now scripted, likewise.
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1000.), gpui_kit::px(4000.)),
            cx,
        );
        gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        }
    });
    let (window, page) = app.open_window(options, |window, cx| {
        cx.new(|cx| SettingsPage::new(window, cx))
    });
    let window = window
        .downcast::<gpui_kit::base::Root>()
        .expect("the window's root");
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx().run_until_parked();
    let mut settings = Settings {
        app,
        script,
        window,
        page,
        shell,
    };
    settings.drawn(|_, _| ());
    settings
}

impl Settings {
    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    /// Show one category, as the sidebar does.
    fn show(&mut self, section: Section) {
        let page = self.page.clone();
        self.app
            .cx()
            .update(|cx| page.update(cx, |page, cx| page.show(section, cx)));
        self.drawn(|_, _| ());
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.find(id).disabled() != Some(true))
    }

    fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).label().map(str::to_string))
    }

    fn checked(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).checked())
    }

    fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).selected())
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    /// Press where the element named `label` is drawn, as a pointer would: a dialog's button.
    fn click_label(&mut self, label: &str) {
        let at = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.press_at(at);
    }

    /// Press the open dialog's button `id` ("ok" or "cancel"), named `label`: a button of the
    /// page's own may have its name too ("Delete", "Disconnect").
    fn dialog(&mut self, id: &'static str, label: &str) {
        let id = ElementId::from(id);
        let at = self.drawn(|window, _| {
            window
                .find_all_by_label(label)
                .into_iter()
                .find(|element| element.path().contains(&id))
                .unwrap_or_else(|| panic!("a dialog's {label:?}"))
                .bounds()
                .center()
        });
        self.press_at(at);
    }

    /// Press a dialog's OK, named `label`.
    fn confirm(&mut self, label: &str) {
        self.dialog("ok", label);
    }

    /// Press a dialog's Cancel.
    fn cancel(&mut self) {
        self.dialog("cancel", "Cancel");
    }

    /// Whether a dialog is open.
    fn asking(&mut self) -> bool {
        self.drawn(|window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.has_active_dialog(cx)
        })
    }

    /// The notifications the window shows now.
    fn notifications(&mut self) -> usize {
        self.drawn(|window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.notifications(cx).len()
        })
    }

    /// The core sends `event`, as the real core sends a download's progress.
    fn core_sends(&mut self, event: kchess_ui_app::core::CoreEvent) {
        self.app.cx().update(|cx| {
            let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(kchess_ui_app::core::ClientEvent::Event(event))
            });
        });
        self.drawn(|_, _| ());
    }

    /// Time passes.
    fn wait(&mut self, time: std::time::Duration) {
        self.app.cx().executor().advance_clock(time);
        self.drawn(|_, _| ());
    }

    /// Change the settings as another window or the app's own controls would.
    fn change(&mut self, change: impl FnOnce(&mut kchess_contracts::types::Settings) + 'static) {
        self.app
            .cx()
            .update(|cx| crate::settings::change(cx, change));
        self.drawn(|_, _| ());
    }

    fn press_at(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) {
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
        self.app.cx().run_until_parked();
    }

    /// The settings as the app holds them now: what Settings changed, to be saved.
    fn settings(&mut self) -> kchess_contracts::types::Settings {
        self.app.cx().update(|cx| {
            cx.global::<crate::settings::SettingsHandle>()
                .0
                .read(cx)
                .settings
                .clone()
        })
    }

    fn engine_bundled(&mut self) -> Option<bool> {
        let page = self.page.clone();
        self.app
            .cx()
            .update(|cx| page.read(cx).engine.as_ref().map(|status| status.bundled))
    }
}

