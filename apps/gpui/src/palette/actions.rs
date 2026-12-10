//! Playing (Stockfish, online, a new board), the app's own commands and followed players.

use gpui_kit::*;

use super::command::{Command, Kind};
use crate::assets::icon;
use crate::settings::SettingsHandle;
use kchess_ui::text;

/// Stockfish at each level and side, online games, a new analysis board.
pub(super) fn play_commands(cx: &App) -> Vec<Command> {
    let levels: Vec<String> = cx
        .global::<SettingsHandle>()
        .0
        .read(cx)
        .settings
        .core
        .engine_levels
        .iter()
        .filter_map(|level| {
            serde_json::to_value(level)
                .ok()?
                .as_str()
                .map(str::to_string)
        })
        .collect();
    let mut list = Vec::new();
    for level in levels {
        let info = crate::game::engine_level(&level);
        let name = info.map_or(level.clone(), |info| info.label.clone());
        let strength = info
            .and_then(|info| info.elo)
            .map_or(text::FULL_STRENGTH.to_string(), |elo| format!("~{elo}"));
        for (color, color_label) in [
            ("white", text::SIDE_WHITE),
            ("black", text::SIDE_BLACK),
            ("random", text::app::RANDOM_SIDE),
        ] {
            let level = level.clone();
            list.push(
                Command::new(
                    format!("play:stockfish:{level}:{color}"),
                    text::app::play_stockfish(&name),
                    icon("cpu"),
                    move |window, cx| crate::pages::computer::play_level(&level, color, window, cx),
                )
                .kind(if color == "white" {
                    Kind::Command
                } else {
                    Kind::OtherSide
                })
                .detail(format!("{strength} · {color_label}"))
                .keywords("computer bot engine ai"),
            );
        }
    }
    if !crate::accounts::handle(cx).read(cx).connected().is_empty() {
        for (minutes, increment) in [
            (3., 2.),
            (5., 0.),
            (10., 0.),
            (10., 5.),
            (15., 10.),
            (30., 0.),
        ] {
            if !kchess_domain::records::time_control::can_play_online(minutes, increment, false) {
                continue;
            }
            let perf = kchess_domain::records::time_control::perf_for(minutes, increment);
            for rated in [false, true] {
                list.push(
                    Command::new(
                        format!(
                            "play:online:{minutes}+{increment}:{}",
                            if rated { "rated" } else { "casual" }
                        ),
                        text::app::play_online(&minutes, &increment),
                        icon("globe"),
                        move |window, cx| {
                            crate::pages::online::play(minutes, increment, rated, window, cx)
                        },
                    )
                    .detail(format!(
                        "{perf} · {}",
                        if rated {
                            text::app::RATED
                        } else {
                            text::app::CASUAL
                        }
                    ))
                    .keywords("lichess seek opponent"),
                );
            }
        }
    }
    list.push(
        Command::new(
            "play:analysis",
            text::app::NEW_ANALYSIS_BOARD,
            icon("microscope"),
            crate::pages::analysis::new_board,
        )
        .keywords("empty start position"),
    );
    list
}

pub(super) fn help_commands(whole: bool) -> Vec<Command> {
    crate::help::ARTICLES
        .iter()
        .map(|article| {
            let key = article.key;
            Command::new(
                format!("help:{key}"),
                article.title(),
                icon(article.icon),
                move |window, cx| crate::help::open(Some(key), window, cx),
            )
            .detail(text::app::HELP)
            .keywords(if whole {
                article.words()
            } else {
                article.keywords.to_string()
            })
        })
        .collect()
}

/// Syncing or connecting Lichess, and the sidebar.
pub(super) fn app_commands(cx: &App) -> Vec<Command> {
    let connected = !crate::accounts::handle(cx).read(cx).connected().is_empty();
    let sidebar = crate::shell::sidebar_open(cx);
    let mut list = vec![
        if connected {
            Command::new(
                "app:sync",
                text::app::SYNC_LICHESS_GAMES,
                icon("refresh-cw"),
                |window, cx| {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.sync(None, window, cx))
                },
            )
            .keywords("download update import")
        } else {
            Command::new(
                "app:connect",
                text::app::CONNECT_LICHESS_ACCOUNT,
                icon("log-in"),
                |window, cx| {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.connect(window, cx))
                },
            )
            .keywords("sign in login oauth online")
        },
        Command::new(
            "app:sidebar",
            if sidebar {
                text::HIDE_SIDEBAR
            } else {
                text::SHOW_SIDEBAR
            },
            icon("panel-left"),
            crate::shell::toggle_sidebar,
        )
        .keywords("toggle navigation")
        .kbds(crate::menu::keys(&crate::menu::ToggleSidebar, cx)),
        Command::new(
            "app:help",
            text::app::KCHESS_HELP,
            icon("circle-help"),
            |window, cx| crate::help::open(None, window, cx),
        )
        .keywords("help guide manual how documentation support problem")
        .kbds(crate::menu::keys(&crate::help::ShowHelp, cx)),
        Command::new(
            "app:shortcuts",
            text::app::KEYBOARD_SHORTCUTS_2,
            icon("keyboard"),
            crate::shortcuts::open,
        )
        .keywords("keys hotkeys help")
        .kbds(crate::menu::keys(&crate::menu::ShowShortcuts, cx)),
        Command::new(
            "app:whats-new",
            text::app::WHATS_NEW,
            icon("rocket"),
            crate::whats_new::open,
        )
        .keywords("release notes changelog update version"),
    ];
    list.extend(window_commands(cx));
    // A development build's own: every shared widget in each state.
    #[cfg(debug_assertions)]
    list.push(
        Command::new(
            "dev:gallery",
            text::app::COMPONENT_GALLERY,
            icon("palette"),
            crate::gallery::open,
        )
        .keywords("widgets components design system"),
    );
    // Studies' Lichess tab is there only with an account.
    if connected {
        list.push(
            Command::new(
                "studies:lichess",
                text::app::LICHESS_STUDIES,
                icon("cloud"),
                crate::pages::studies::open_lichess,
            )
            .detail(text::PAGE_STUDIES)
            .keywords("account cloud chapters"),
        );
    }
    list
}

fn window_commands(cx: &App) -> Vec<Command> {
    let mut list = vec![
        Command::new(
            "app:zoom-in",
            text::app::LARGER_INTERFACE,
            icon("monitor"),
            |window, cx| crate::interface_zoom::step_window(1, window, cx),
        )
        .keywords("zoom in bigger text size scale")
        .kbds(crate::menu::keys(&crate::menu::ZoomIn, cx)),
        Command::new(
            "app:zoom-out",
            text::app::SMALLER_INTERFACE,
            icon("monitor"),
            |window, cx| crate::interface_zoom::step_window(-1, window, cx),
        )
        .keywords("zoom out text size scale")
        .kbds(crate::menu::keys(&crate::menu::ZoomOut, cx)),
        Command::new(
            "app:actual-size",
            text::app::INTERFACE_AT_ITS_USUAL_SIZE,
            icon("monitor"),
            |window, cx| crate::interface_zoom::step_window(0, window, cx),
        )
        .keywords("zoom reset actual size auto scale")
        .kbds(crate::menu::keys(&crate::menu::ActualSize, cx)),
        Command::new(
            "app:full-screen",
            text::app::FULL_SCREEN,
            icon("maximize"),
            |window, _| window.toggle_fullscreen(),
        )
        .keywords("window maximize")
        .kbds(crate::menu::keys(&crate::menu::ToggleFullScreen, cx)),
        Command::new(
            "app:notifications",
            text::app::NOTIFICATIONS,
            icon("bell"),
            crate::notifications::centre::toggle_panel,
        )
        .keywords("alerts bell messages")
        .kbds(crate::menu::keys(&crate::menu::ShowNotifications, cx)),
        Command::new(
            "app:sound",
            if crate::settings::frontend(cx).sound_enabled {
                text::app::TURN_GAME_SOUNDS_OFF
            } else {
                text::app::TURN_GAME_SOUNDS_ON
            },
            icon("volume-2"),
            |_, cx| {
                crate::settings::change(cx, |settings| {
                    settings.frontend.sound_enabled = !settings.frontend.sound_enabled
                })
            },
        )
        .keywords("mute audio")
        .kbds(crate::menu::keys(&crate::menu::ToggleSound, cx)),
    ];
    if crate::notifications::centre::unread(cx) > 0 {
        list.push(
            Command::new(
                "app:mark-read",
                text::app::MARK_ALL_NOTIFICATIONS_READ,
                icon("check"),
                |_, cx| crate::notifications::centre::mark_read(None, cx),
            )
            .keywords("alerts bell clear"),
        );
    }
    list
}

/// Followed players' profiles and challenges.
pub(super) fn player_commands(cx: &App) -> Vec<Command> {
    let accounts = crate::accounts::handle(cx).read(cx);
    let connected = !accounts.connected().is_empty();
    let mut list = Vec::new();
    for friend in accounts.tracked() {
        let name = friend.username;
        let profile = name.clone();
        list.push(
            Command::new(
                format!("player:{name}"),
                format!("@{name}"),
                icon("user"),
                move |window, cx| crate::pages::players::open_player(&profile, window, cx),
            )
            .detail(text::app::PROFILE)
            .keywords("following friend"),
        );
        if connected {
            for rated in [false, true] {
                let target = name.clone();
                list.push(
                    Command::new(
                        format!(
                            "challenge:{name}:{}",
                            if rated { "rated" } else { "casual" }
                        ),
                        text::app::challenge(&name),
                        icon("swords"),
                        move |window, cx| {
                            crate::pages::online::challenge_rated(&target, rated, window, cx)
                        },
                    )
                    .detail(if rated {
                        text::app::RATED
                    } else {
                        text::app::CASUAL
                    })
                    .keywords("play game invite"),
                );
            }
        }
    }
    list
}
