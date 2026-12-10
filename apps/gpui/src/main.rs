//! KChess as a GPUI Kit application over the Rust core: the profile's games, settings and
//! accounts, drawn natively.

#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]
// A Windows GUI program: release builds open no console window beside the app (logs go to the
// profile's log file). Debug builds keep the console for `cargo run` output.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

mod account_menu;
mod assets;
mod background;
#[cfg(feature = "bench")]
#[expect(
    clippy::disallowed_types,
    reason = "the benchmark writes its report as JSON for the tools that compare runs"
)]
mod bench;
mod core;
mod dock_icon;
#[cfg(test)]
mod e2e;
#[cfg(debug_assertions)]
mod gallery;
#[cfg(test)]
mod gpui_patches;
mod help;
mod launch;
mod links;
mod menu;
mod notifications;
mod pages;
mod palette;
mod primary_menu;
mod profile;
mod report;
mod setting_notice;
mod shell;
mod shortcuts;
mod startup;
mod theme;
mod updates;
mod whats_new;
mod window_state;
// Only the app itself stamps the shortcuts: a test run would change its runner's.

use gpui_kit::*;
use kchess_contracts::Level;
use kchess_ui::text;
// The design system (`crates/kchess-ui`), under the names the app's modules use.
use kchess_ui::{dates, motion, quick_pick};
// The app's services (`crates/kchess-ui-app`), under the names the app's modules use.
use kchess_ui_app::{
    accounts, lichess_engines, log, network, played, prefs, quit, reviews, settings, slow_calls,
    studies, timer,
};
// The board and the games on it (`crates/kchess-ui-board`).
use kchess_ui_board::{ai, export, game, sound, voice, widgets};
// The lists and databases (`crates/kchess-ui-data`).
use kchess_ui_data::{game_db, player_search, puzzle_db};
// The pages as the shell drives them (`crates/kchess-ui-nav`).
use kchess_ui_nav::{interface_zoom, part, swipe};
// The live Lichess game, which the whole app reads (`crates/kchess-page-online`).
use pages::online::state as online;

fn main() {
    launch::mark_start();
    let data_dir = match profile::data_dir() {
        Ok(dir) => dir,
        Err(cause) => {
            log::write(
                Level::Error,
                "app",
                &format!("The profile could not be created: {cause}"),
            );
            std::process::exit(1);
        }
    };
    log::init(&data_dir);
    log::write(
        Level::Info,
        "diagnostics",
        &format!(
            "KChess started (GPUI) {{ sessionId: {}, version: {}, client: gpui, platform: {}, arch: {} }}",
            log::session_id(),
            updates::current_version(),
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
    if updates::leave_bridge_folder() {
        return;
    }
    let app = gpui_kit::application().with_assets(assets::Assets);
    // macOS keeps KChess running with no window; the Dock icon brings one back.
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            if cx.has_global::<startup::Started>() {
                open_main_window(cx);
            } else {
                launch::reopen(cx);
            }
        }
        cx.activate(true);
    });
    app.run(move |cx| {
        cx.set_global(core::AppLayout(std::sync::Arc::new(
            kchess_client::Layout::current(),
        )));
        startup::init(cx);
        cx.set_global(kchess_ui::Logger(log::write));
        motion::init(cx);
        kchess_ui::contrast::init(cx);
        kchess_ui::text_scale::init(cx);
        kchess_ui::locale::follow_system();
        kchess_ui::text::follow_environment();
        kchess_ui::direction::follow_language(cx);
        launch::begin(data_dir.clone(), cx);
    });
}

fn core_ready(data_dir: &std::path::Path, cx: &mut App) {
    kchess_ui_app::crashes::watch(data_dir, &updates::current_version());
    cx.on_app_quit(quit::quit).detach();
    dock_icon::apply(cx);
    startup::start(cx);
}

/// The models, from the profile the core has read (its settings and library read once for
/// them), then the window.
fn start_models(profile: startup::Profile, cx: &mut App) {
    let startup::Profile {
        settings,
        library,
        themes,
        view_preferences,
    } = profile;
    let library = &library;
    settings::init(settings, themes, cx);
    prefs::start(view_preferences, cx);
    kchess_ui_app::interface_language::follow(cx, menu::relabel);
    kchess_ui_app::notifications::init(cx);
    let profile_dir = profile::data_dir().unwrap_or_default();
    interface_zoom::init(&profile_dir, cx);
    window_state::init(&profile_dir, cx);
    played::init(library, cx);
    studies::init(library, cx);
    reviews::init(cx);
    pages::analysis::init(cx);
    cx.set_global(accounts::AccountHooks {
        connected: Some(online::account_connected),
        signed_out: Some(pages::puzzles::signed_out),
        restart_pages: Some(shell::restart_pages),
    });
    // What Settings shows of the app's own: its updater, its tray icon, its version and folder.
    cx.set_global(pages::settings::host::Host {
        version: Some(updates::current_version),
        install_path: Some(updates::install_path),
        tray_shown: Some(background::tray_shown),
        tray_unavailable: Some(background::tray_unavailable),
        updater: Some(pages::settings::host::Updater {
            card: updates::view::card,
            can_check: updates::view::can_check,
        }),
        follow: Some(updates::view::follow_settings),
        open_privacy: Some(|window, cx| help::open(Some("privacy"), window, cx)),
        quit: Some(|cx| cx.dispatch_action(&menu::Quit)),
    });
    // A player's name opens their profile on the Players page, a FIDE id their FIDE card.
    cx.set_global(player_search::OpenPlayer(pages::players::open_player));
    cx.set_global(player_search::OpenFidePlayer(
        pages::players::open_fide_player,
    ));
    accounts::init(cx);
    ai::init(cx);
    lichess_engines::init(cx);
    puzzle_db::init(cx);
    kchess_ui_data::downloads::handle(cx);
    game_db::init(cx);
    updates::init(cx);
    sound::init(cx);
    // Before the online state, which checks Lichess again when the network returns.
    network::init(cx);
    // The live game's alerts, with their system notification's buttons.
    cx.set_global(pages::online::host::Alerts {
        desktop: |kind, title, body, cx| {
            notifications::desktop(kind, title, body, cx);
        },
        your_move: |game, cx| {
            notifications::your_move(game, cx);
        },
        challenge: |id, title, body, cx| {
            notifications::challenge(id, title, body, cx);
        },
    });
    online::init(cx);
    notifications::alert_on_broadcasts(cx);
    notifications::alert_on_following(cx);
    voice::init(cx);
    cx.set_global(startup::Started);
    // After the online state and settings, whose state its menu shows.
    background::init(cx);
    if background::starts_hidden(cx) {
        background::went_to_background(cx);
    } else {
        open_main_window(cx);
    }
}

/// A blank stand-in window for the dialog below.
struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The core could not open the profile (another KChess release has it open, naming the app to
/// update; `docs/shared-core.md`): say so in a dialog, then quit.
fn explain_and_quit(message: String, cx: &mut App) {
    if let Some(window) = launch::current(cx) {
        let asked = window.update(cx, |_, window, cx| {
            let answer = window.prompt(
                PromptLevel::Warning,
                text::app::KCHESS_CANNOT_OPEN_THIS_PROFILE.as_str(),
                Some(&message),
                &[text::app::QUIT.as_str()],
                cx,
            );
            cx.spawn(async move |cx| {
                let _ = answer.await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        if asked.is_ok() {
            return;
        }
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(420.), px(160.)), cx)),
        ..WindowOptions::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        let answer = window.prompt(
            PromptLevel::Warning,
            text::app::KCHESS_CANNOT_OPEN_THIS_PROFILE.as_str(),
            Some(&message),
            &[text::app::QUIT.as_str()],
            cx,
        );
        cx.spawn(async move |cx| {
            let _ = answer.await;
            cx.update(|cx| cx.quit());
        })
        .detach();
        cx.new(|_| Blank)
    });
    when_open(opened, cx, |opened, cx| {
        if opened.is_err() {
            cx.quit();
        }
    });
}

/// Hands `done` the window `opening` opens, or why it could not: GPUI opens a window on a later
/// turn of the loop.
fn when_open<V: 'static>(
    opening: Task<Result<(AnyWindowHandle, Entity<V>)>>,
    cx: &mut App,
    done: impl FnOnce(Result<(AnyWindowHandle, Entity<V>)>, &mut App) + 'static,
) {
    cx.spawn(async move |cx| {
        let opened = opening.await;
        cx.update(|cx| done(opened, cx));
    })
    .detach();
}

/// `when_open`, writing to the log, under `what`, a window that could not open.
fn log_unless_open<V: 'static>(
    opening: Task<Result<(AnyWindowHandle, Entity<V>)>>,
    what: &'static str,
    cx: &mut App,
    failed: impl FnOnce(&mut App) + 'static,
) {
    when_open(opening, cx, move |opened, cx| {
        if let Err(cause) = opened {
            log::write(
                Level::Error,
                "app",
                &format!("{what} could not open: {cause}"),
            );
            failed(cx);
        }
    });
}

/// The window, where and as it was left.
fn main_window_options(cx: &mut App) -> WindowOptions {
    main_window_options_at(window_state::bounds(cx).0)
}

fn main_window_options_at(window_bounds: Option<WindowBounds>) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(profile::APP_NAME.into()),
            appears_transparent: true,
            // Beside the sidebar toggle; `interface_zoom::apply` keeps them on the
            // top bar's middle at every interface size.
            traffic_light_position: Some(point(px(12.), px(21.))),
        }),
        window_bounds,
        window_min_size: Some(size(
            px(window_state::MIN_SIZE.0),
            px(window_state::MIN_SIZE.1),
        )),
        app_id: Some("com.kchess.app".into()),
        // The window draws its own title bar, which moves and zooms it (`shell::title_bar`,
        // GPUI Kit's `TitleBar`); otherwise macOS answers a double click on its top 28px too,
        // zooming the window a second time, and delays clicks there to tell double ones apart.
        app_owns_titlebar_drag: true,
        ..WindowOptions::default()
    }
}

fn open_main_window(cx: &mut App) {
    open_main_window_then(cx, |_, _| {});
}

/// `open_main_window`, running `then` in the window once it is open.
fn open_main_window_then(cx: &mut App, then: impl FnOnce(AnyWindowHandle, &mut App) + 'static) {
    launch::present(
        cx,
        main_window_options,
        |window, cx| cx.new(|cx| shell::Workspace::new(window, cx)),
        move |window, cx| {
            launch::finish(window, cx);
            #[cfg(feature = "bench")]
            bench::start(window, cx);
            then(window, cx);
        },
    );
}
