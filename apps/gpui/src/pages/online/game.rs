//! The live game: players with clocks and how their
//! connections look, the board, offers and the opponent leaving, the moves, and the actions for a
//! game on and over.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shakmaty::Color;

use super::OnlinePage;
use crate::assets::icon;
use crate::game::played::PlayedGame;
use crate::game::surface::{self, Steps};
use crate::game::view;
use crate::online::{OnlineHandle, OnlineState, Phase};
use crate::play_layout::{PANEL_MAX, PANEL_MIN, panel_style};
use crate::settings::SettingsHandle;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _, Side, Tone};
use kchess_contracts::ErrorKind;
use kchess_contracts::types::{DeclineReason, OnlineAction, OnlinePhase};
use kchess_domain::online_game::model::{Model, Offer};

/// The player may touch pieces: the game is on, at its last move.
pub fn can_play(online: &OnlineState) -> bool {
    online.phase == Phase::Playing && online.view_ply.is_none()
}

fn action(name: OnlineAction) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| crate::online::handle(cx).update(cx, |online, cx| online.action(name, cx))
}

/// What the live game's buttons do, for Quick Pick to offer the same.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LiveAction {
    Berserk,
    Takeback,
    OfferDraw,
    /// Fifteen seconds on the opponent's clock.
    AddTime,
    Resign,
    Abort,
    Rematch,
    NewOpponent,
    Analyse,
    NewGame,
    CancelSeek,
    Flip,
}

/// The actions the game's buttons allow now: while it is sought, played, or once it is over.
pub(crate) fn live_actions(online: &OnlineState) -> Vec<LiveAction> {
    match online.phase {
        Phase::Playing => playing_actions(online),
        Phase::Seeking => vec![LiveAction::CancelSeek],
        Phase::Finished => {
            let model = online.model();
            let mut actions = Vec::new();
            let tournament = !model.online_tournament.is_empty();
            // A rematch on its way is not sent twice: its button shows it loading meanwhile.
            if model.last_game.is_some() && !tournament && !online.busy {
                actions.push(LiveAction::Rematch);
                if online.new_opponent_form().is_some() {
                    actions.push(LiveAction::NewOpponent);
                }
            }
            actions.push(LiveAction::Analyse);
            actions.extend([LiveAction::NewGame, LiveAction::Flip]);
            actions
        }
        _ => Vec::new(),
    }
}

fn playing_actions(online: &OnlineState) -> Vec<LiveAction> {
    let model = online.model();
    // Before each side has moved the game is aborted, not resigned.
    let started = view::sans(online.setup(), &online.moves()).len() >= 2;
    let berserk = !model.online_tournament.is_empty()
        && model.online_clock_config.is_some()
        && !model.berserked
        && model.own_moves() == 0;
    let mut actions = Vec::new();
    if berserk {
        actions.push(LiveAction::Berserk);
    }
    if started && model.takeback_offer == Offer::None {
        actions.push(LiveAction::Takeback);
    }
    if started && model.draw_offer == Offer::None {
        actions.push(LiveAction::OfferDraw);
    }
    // Time is given only on a running clock, to a player (Lichess's computer takes none), and not
    // in an arena, whose clocks are its own.
    if !online.correspondence()
        && !model.opponent_id.is_empty()
        && model.online_clock_config.is_some()
        && model.online_tournament.is_empty()
    {
        actions.push(LiveAction::AddTime);
    }
    actions.push(if started {
        LiveAction::Resign
    } else {
        LiveAction::Abort
    });
    actions.push(LiveAction::Flip);
    actions
}

/// Run an action as its button does, if the game still allows it; resigning asks first.
pub(crate) fn run_live_action(action: LiveAction, window: &mut Window, cx: &mut App) {
    let online = crate::online::handle(cx);
    if !live_actions(online.read(cx)).contains(&action) {
        return;
    }
    let name = match action {
        LiveAction::Resign => return ask_resign(window, cx),
        LiveAction::Analyse => return analyse(window, cx),
        LiveAction::Rematch => return online.update(cx, |online, cx| online.rematch(cx)),
        LiveAction::NewOpponent => {
            return online.update(cx, |online, cx| online.new_opponent(cx));
        }
        LiveAction::NewGame | LiveAction::CancelSeek => {
            return online.update(cx, |online, cx| online.stop(cx));
        }
        LiveAction::Flip => return flip(cx),
        LiveAction::Berserk => OnlineAction::Berserk,
        LiveAction::Takeback => OnlineAction::Takeback,
        LiveAction::OfferDraw => OnlineAction::OfferDraw,
        LiveAction::AddTime => OnlineAction::AddTime,
        LiveAction::Abort => OnlineAction::Abort,
    };
    online.update(cx, |online, cx| online.action(name, cx));
}

/// The board turned round, as its button does.
fn flip(cx: &mut App) {
    crate::online::handle(cx).update(cx, |online, cx| {
        online.flipped = !online.flipped;
        cx.notify();
    });
}

fn ask_resign(window: &mut Window, cx: &mut App) {
    crate::widgets::confirm_danger(
        window,
        cx,
        "Resign this game?",
        "Your opponent will be awarded the win",
        "Resign",
        |_, cx| {
            crate::online::handle(cx)
                .update(cx, |online, cx| online.action(OnlineAction::Resign, cx));
        },
    );
}

/// The game's connection is gone for good: what happened, and the one action that helps. Asked
/// over the game's page only, once per loss: when the loss arrives while the page is shown, or
/// when the page is opened on a loss not yet asked about (a game resumed on launch).
pub(crate) fn connection_lost(window: &mut Window, cx: &mut App) {
    if crate::shell::current_page(cx) != Some(crate::pages::Page::Online) {
        return;
    }
    let handle = crate::online::handle(cx);
    if handle.read(cx).phase != Phase::Disconnected
        || !handle.update(cx, |online, _| online.mark_alerted())
    {
        return;
    }
    let online = handle.read(cx);
    let failure = connection_failure(online);
    let status = online.model().online_status.clone();
    let id = online.id().to_string();
    crate::widgets::open_alert_dialog(window, cx, move |dialog: AlertDialog, _, _| {
        let ok = match failure {
            Failure::Login => "Account settings",
            Failure::Refused => "Watch",
            Failure::Interrupted | Failure::Checking | Failure::Elsewhere => "Reconnect",
        };
        let id = id.clone();
        dialog
            .title(failure.title())
            .description(status.clone())
            .ok_text(ok)
            .cancel_text("Close")
            .show_cancel(true)
            .on_ok(move |_, window, cx| {
                match failure {
                    Failure::Login => crate::shell::open_settings(
                        crate::pages::settings::Section::Accounts,
                        window,
                        cx,
                    ),
                    Failure::Refused => {
                        crate::online::handle(cx).update(cx, |online, cx| online.stop(cx));
                        crate::pages::watch::watch_game(&id, window, cx)
                    }
                    _ => crate::online::handle(cx).update(cx, |online, cx| online.reconnect(cx)),
                }
                true
            })
    });
}

/// One of the game's actions under the moves: they share the row, each at least wide enough
/// for its label, and wrap evenly when the panel is narrow.
fn action_button(id: &'static str) -> Button {
    // gpui-lints: allow(unnamed_button) each caller gives it its label
    Button::new(id).flex_1().min_w(px(120.))
}

/// An offer or a notice above the moves.
fn offer(glyph: &'static str, text: String, buttons: Vec<AnyElement>, palette: &Palette) -> Div {
    h_flex()
        .gap(px(8.))
        .flex_wrap()
        .px(px(12.))
        .py(px(8.))
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.elevated)
        .text_size(px(13.))
        .child(icon(glyph).size(px(16.)).flex_none())
        .child(div().flex_1().min_w(px(120.)).child(text))
        .children(buttons)
}

/// Connection quality from a round trip, in the bands Lichess uses for its signal bars.
fn signal_from_latency(ms: f64) -> usize {
    match ms {
        ms if ms < 150. => 4,
        ms if ms < 300. => 3,
        ms if ms < 500. => 2,
        _ => 1,
    }
}

const QUALITY: [&str; 5] = ["", "Poor", "Fair", "Good", "Great"];

/// The recent round trips to Lichess: the last, the average and the worst.
fn ping_stats(samples: &[f64]) -> Option<(f64, f64, f64)> {
    let current = *samples.last()?;
    let average = (samples.iter().sum::<f64>() / samples.len() as f64).round();
    let worst = samples.iter().copied().fold(f64::MIN, f64::max);
    Some((current, average, worst))
}

/// The graph's points, 0 to 1 across and down from the top, against at least 200 ms.
fn ping_points(samples: &[f64]) -> Vec<(f32, f32)> {
    if samples.len() < 2 {
        return Vec::new();
    }
    let ceiling = samples.iter().copied().fold(200., f64::max);
    samples
        .iter()
        .enumerate()
        .map(|(index, ms)| {
            let x = index as f32 / (samples.len() - 1) as f32;
            let y = 1. - (ms.min(ceiling) / ceiling) as f32;
            (x, y)
        })
        .collect()
}

/// A label and its value in a connection panel's rows.
fn connection_row(label: &'static str, value: String, palette: &Palette) -> Div {
    h_flex()
        .justify_between()
        .gap(px(16.))
        .child(div().text_color(palette.text_muted).child(label))
        .child(div().font_weight(FontWeight::MEDIUM).child(value))
}

/// Your connection, shown when your connection line is pointed at.
fn own_connection_panel(cx: &App, palette: &Palette) -> Stateful<Div> {
    let online = crate::online::handle(cx).read(cx);
    let stats = ping_stats(&online.latency);
    let points = ping_points(&online.latency);
    let downloaded = crate::accounts::handle(cx)
        .read(cx)
        .downloaded(online.account());
    let line = palette.primary;
    v_flex()
        .id("own-connection-panel")
        .w(px(240.))
        .gap(px(8.))
        .text_size(px(12.))
        .aria_label("Your connection")
        .child(
            h_flex()
                .justify_between()
                .child(match stats {
                    Some((current, _, _)) => h_flex()
                        .items_baseline()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(format!("{}", current.round())),
                        )
                        .child(div().text_color(palette.text_muted).child("ms ping")),
                    None => h_flex()
                        .text_color(palette.text_muted)
                        .child("Measuring ping…"),
                })
                .children(stats.map(|(current, _, _)| {
                    div()
                        .text_color(palette.success)
                        .child(QUALITY[signal_from_latency(current)])
                })),
        )
        .when(!points.is_empty(), |panel| {
            panel.child(
                div()
                    .id("ping-graph")
                    .role(Role::Image)
                    .aria_label("Recent ping")
                    .w_full()
                    .h(px(36.))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, (), window, _| {
                                let (width, height) =
                                    (bounds.size.width.as_f32(), bounds.size.height.as_f32());
                                let at = |(x, y): (f32, f32)| {
                                    point(
                                        bounds.origin.x + px(x * width),
                                        bounds.origin.y + px(1. + y * (height - 2.)),
                                    )
                                };
                                let mut path = PathBuilder::stroke(px(1.5));
                                path.move_to(at(points[0]));
                                for point in &points[1..] {
                                    path.line_to(at(*point));
                                }
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, line);
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
        })
        .child(connection_row(
            "Average / worst",
            stats.map_or("—".into(), |(_, average, worst)| {
                format!("{average} / {} ms", worst.round())
            }),
            palette,
        ))
        .child(connection_row(
            "Last move accepted in",
            online
                .move_ack
                .map_or("—".into(), |ms| format!("{} ms", ms.round())),
            palette,
        ))
        .child(connection_row(
            "Downloaded this account",
            widgets::format_bytes(downloaded),
            palette,
        ))
        .child(div().text_color(palette.text_muted).child(format!(
            "Measured against lichess.org every {} s",
            crate::online::PRESENCE_EVERY.as_secs()
        )))
}

/// The opponent's connection as Lichess reports it.
fn opponent_connection_panel(cx: &App, palette: &Palette) -> Stateful<Div> {
    let online = crate::online::handle(cx).read(cx);
    let model = online.model();
    let name = model.online_opponent.clone();
    let them = model.opponent_id.to_lowercase();
    let entry = online
        .presence
        .as_ref()
        .and_then(|report| report.users.get(&them));
    let (status, signal) = if model.opponent_gone {
        ("Disconnected".to_string(), "—".to_string())
    } else {
        match entry {
            None => ("Checking…".to_string(), "—".to_string()),
            Some(entry) => (
                if entry.online {
                    "Online".to_string()
                } else {
                    "Offline".to_string()
                },
                entry
                    .signal
                    .as_ref()
                    .and_then(serde_json::Number::as_u64)
                    .filter(|signal| (1..=4).contains(signal))
                    .map_or("—".into(), |signal| {
                        format!("{} · {signal} of 4", QUALITY[signal as usize])
                    }),
            ),
        }
    };
    v_flex()
        .id("opponent-connection-panel")
        .w(px(220.))
        .gap(px(8.))
        .text_size(px(12.))
        .aria_label(format!("{name}'s connection"))
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .child(connection_row("Status", status, palette))
        .child(connection_row("Signal", signal, palette))
        .child(
            div()
                .text_color(palette.text_muted)
                .child("As reported by Lichess"),
        )
}

/// "Online · 84 ms", or how the opponent's connection looks, with its panel when pointed at.
fn connection(online: &OnlineState, mine: bool, palette: &Palette) -> Option<AnyElement> {
    if online.phase != Phase::Playing || online.correspondence() {
        return None;
    }
    let report = online.presence.as_ref();
    let (text, color) = if mine {
        let me = online.account().to_lowercase();
        match online.latency.last() {
            None => ("Measuring…".to_string(), palette.text_muted),
            Some(ms) => {
                let offline = report
                    .and_then(|r| r.users.get(&me))
                    .is_some_and(|entry| !entry.online);
                (
                    format!(
                        "{} · {} ms",
                        if offline { "Offline" } else { "Online" },
                        ms.round()
                    ),
                    if offline {
                        palette.error
                    } else {
                        palette.success
                    },
                )
            }
        }
    } else if online.model().opponent_gone {
        ("Away".to_string(), palette.warning)
    } else {
        let them = online.model().opponent_id.to_lowercase();
        match report.and_then(|r| r.users.get(&them)) {
            Some(entry) => {
                if entry.online {
                    ("Online".to_string(), palette.success)
                } else {
                    ("Offline".to_string(), palette.error)
                }
            }
            _ => ("Checking…".to_string(), palette.text_muted),
        }
    };
    let palette = *palette;
    Some(
        HoverCard::new(if mine {
            "own-connection"
        } else {
            "opponent-connection"
        })
        .open_delay(std::time::Duration::from_millis(200))
        .trigger(
            h_flex()
                .gap(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::NORMAL)
                .text_color(color)
                .child(div().size(px(8.)).rounded_full().bg(color))
                .child(text),
        )
        .content(move |_, _, cx| {
            if mine {
                own_connection_panel(cx, &palette)
            } else {
                opponent_connection_panel(cx, &palette)
            }
        })
        .into_any_element(),
    )
}

impl Steps for OnlinePage {
    fn steps(&self, cx: &App) -> Option<(usize, usize)> {
        let online = crate::online::handle(cx);
        let online = online.read(cx);
        Some((online.ply(), online.moves().len()))
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        crate::online::handle(cx).update(cx, |online, cx| online.view_ply(ply, cx));
    }

    fn wheel(&mut self) -> &mut view::Wheel {
        &mut self.wheel
    }
}

impl OnlinePage {
    /// The game's panel at its height beside (or under) the board.
    pub(super) fn render_game_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let online_entity = cx.global::<OnlineHandle>().0.clone();
        let online = online_entity.read(cx);
        let model = online.model().clone();
        let board_size = self.layout.board_size(window);
        let page = cx.weak_entity();
        self.game_panel(online, &model, page, cx, &palette)
            .h(self.layout.panel_height(board_size))
            .into_any_element()
    }

    pub(super) fn game_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let board_size = self.layout.board_size(window);
        // Beside the board the panel is its own cached view; under it, part of the page.
        let panel = if self.layout.is_stacked() {
            self.render_game_panel(window, cx)
        } else {
            self.game_panel
                .clone()
                .cached(panel_style(
                    self.layout.panel_height_px(board_size),
                    PANEL_MAX,
                ))
                .into_any_element()
        };
        let palette = *cx.global::<Palette>();
        let online_entity = cx.global::<OnlineHandle>().0.clone();
        let online = online_entity.read(cx);
        let model = online.model().clone();
        let settings = cx.global::<SettingsHandle>().0.read(cx).settings.clone();
        let setup = online.setup();
        let moves = online.moves();
        let ply = online.ply();
        let color = online.color();
        let orientation = online.orientation();
        let playing = online.phase == Phase::Playing;
        let correspondence = online.correspondence();
        let has_clock = model.online_clock_config.is_some() || correspondence;
        let position = view::position_at(setup, &moves, ply);
        let live_turn = view::turn(view::position_at(setup, &moves, moves.len()).as_ref());
        let fen = position
            .as_ref()
            .map(kchess_domain::rules::make_fen)
            .unwrap_or_default();
        let opponent = model.online_opponent.clone();
        let opponent_id = model.opponent_id.clone();
        let mut pockets = [
            crate::board::pocket(&self.board, Color::White, cx),
            crate::board::pocket(&self.board, Color::Black, cx),
        ];
        let mut line =
            |side: Color| {
                let mine = side == color;
                let rating = if mine {
                    model.online_rating
                } else {
                    model.online_opponent_rating
                };
                let name = match (mine, rating) {
                    (true, Some(rating)) => format!("You ({rating})"),
                    (true, None) => "You".into(),
                    (false, Some(rating)) => format!("{opponent} ({rating})"),
                    (false, None) => opponent.clone(),
                };
                let shown: AnyElement = if !mine && !opponent_id.is_empty() {
                    let link = opponent.clone();
                    div()
                        .id("online-opponent-name")
                        .role(Role::Link)
                        .keyboard_focus(palette.primary)
                        .aria_label(link.clone())
                        .cursor_pointer()
                        .pressable_link()
                        .on_click(move |_, window, cx| {
                            crate::pages::players::open_player(&link, window, cx)
                        })
                        .child(name)
                        .into_any_element()
                } else {
                    div().child(name).into_any_element()
                };
                let running = playing && live_turn == side;
                widgets::player_line(
                    h_flex()
                        .gap(px(8.))
                        .child(widgets::avatar(
                            icon("user"),
                            if side == Color::White {
                                Side::White
                            } else {
                                Side::Black
                            },
                            running,
                            &palette,
                        ))
                        .child(shown)
                        .children(pockets[usize::from(side == Color::Black)].take().or_else(
                            || {
                                widgets::material(
                                    &fen,
                                    side == Color::White,
                                    &settings.frontend.piece_set,
                                    &palette,
                                )
                            },
                        )),
                    connection(online, mine, &palette),
                    has_clock.then(|| {
                        widgets::clock(
                            online.clock_text(kchess_domain::color::name(side)).into(),
                            running,
                            &palette,
                        )
                        .into_any_element()
                    }),
                )
            };
        // A lost connection is told in the panel, so the board never moves for it.
        let board_column = v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(line(!orientation))
            .child(crate::board::resizable(&self.board))
            .child(line(orientation));
        let board_column = surface::wheel(board_column, cx);

        let page = self
            .layout
            .render("online-game", board_column, panel, window, cx);
        // A move waiting to be confirmed takes Return and Escape first.
        surface::keys(page, &self.focus, cx)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !crate::board::page_has_keys(&this.focus, window, cx)
                    || event.keystroke.modifiers.modified()
                {
                    return;
                }
                if this.pending.is_some() {
                    match event.keystroke.key.as_str() {
                        "enter" => this.confirm_move(cx),
                        "escape" => this.cancel_move(cx),
                        _ => {}
                    }
                    if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                        cx.stop_propagation();
                    }
                }
            }))
            .children(self.chat_dock(cx, &palette))
    }

    /// What can be done about a lost connection, under its notice in the panel.
    fn connection_actions(online: &OnlineState) -> Div {
        let has_game = !online.id().is_empty();
        let id = online.id().to_string();
        let failure = connection_failure(online);
        // Only a connection that may come back is worth reconnecting; a login is fixed in
        // Settings, and a game Lichess refused or no longer has can only be watched.
        // Reconnecting from another device's game takes it back here.
        let reconnect = matches!(
            failure,
            Failure::Interrupted | Failure::Checking | Failure::Elsewhere
        );
        let gone = matches!(failure, Failure::Refused);
        h_flex()
            .gap(px(8.))
            .when(reconnect, |row| {
                row.child(
                    Button::new("online-reconnect")
                        .primary()
                        .icon(icon("refresh-cw"))
                        // gpui-lints: allow(icon_per_label) reconnects the game, not the account
                        .label("Reconnect")
                        .loading(online.busy)
                        .on_click(|_, _, cx| {
                            crate::online::handle(cx).update(cx, |online, cx| online.reconnect(cx))
                        }),
                )
            })
            .when(gone && has_game, |row| {
                row.child(
                    Button::new("online-watch")
                        .primary()
                        .label("Watch")
                        .on_click(move |_, window, cx| {
                            crate::online::handle(cx).update(cx, |online, cx| online.stop(cx));
                            crate::pages::watch::watch_game(&id, window, cx)
                        }),
                )
            })
            .when(!gone, |row| {
                row.child(
                    Button::new("online-accounts")
                        .map(|button| {
                            if matches!(failure, Failure::Login) {
                                button.primary()
                            } else {
                                button.outline()
                            }
                        })
                        .label("Account settings")
                        .on_click(|_, window, cx| {
                            crate::shell::open_settings(
                                crate::pages::settings::Section::Accounts,
                                window,
                                cx,
                            )
                        }),
                )
            })
            .when(!has_game || gone, |row| {
                row.child(
                    Button::new("online-another")
                        .ghost()
                        .label("Find another game")
                        .on_click(|_, _, cx| {
                            crate::online::handle(cx).update(cx, |online, cx| online.stop(cx))
                        }),
                )
            })
    }

    fn game_panel(
        &self,
        online: &OnlineState,
        model: &Model,
        page: WeakEntity<OnlinePage>,
        cx: &App,
        palette: &Palette,
    ) -> Div {
        let playing = online.phase == Phase::Playing;
        let moves = online.moves();
        let setup = online.setup();
        let ply = online.ply();
        let sans = view::sans(setup, &moves);
        let reviewing = playing && !can_play(online);
        let variant_name = (!setup.variant.is_standard()).then(|| setup.variant.label());
        let rated = model.online_game_rated;
        let status = model.online_status.clone();
        // While the game is on, one plain line says whose move it is or that an earlier one is
        // looked at: the same height either way, so stepping back leaves the moves in place.
        let turn_line = playing.then(|| {
            if reviewing {
                let last = moves.len();
                widgets::StatusBanner::reviewing(move |_, _, cx| {
                    crate::online::handle(cx).update(cx, |online, cx| online.view_ply(last, cx));
                })
            } else {
                let turn = view::turn(view::position_at(setup, &moves, moves.len()).as_ref());
                widgets::StatusBanner::turn(if turn == online.color() {
                    SharedString::new_static("Your move")
                } else {
                    format!("{}'s move", model.online_opponent).into()
                })
            }
        });
        let banner: Option<(&'static str, String, String)> = if playing {
            None
        } else if online.phase == Phase::Disconnected {
            let failure = connection_failure(online);
            Some((
                "triangle-alert",
                failure.title().into(),
                if matches!(failure, Failure::Interrupted | Failure::Checking) {
                    format!("{status} Clocks are paused until a fresh server update arrives")
                } else {
                    status.clone()
                },
            ))
        } else {
            Some((
                "flag",
                if status.is_empty() {
                    "Game over".into()
                } else {
                    status.clone()
                },
                String::new(),
            ))
        };
        let notices = self.notices(online, model, page, palette);
        let select = move |ply: usize, _: &mut Window, cx: &mut App| {
            crate::online::handle(cx).update(cx, |online, cx| online.view_ply(ply, cx));
        };
        let flip: widgets::ClickHandler = Box::new(move |_, _, cx| flip(cx));
        let actions = self.actions(online, model, cx);
        widgets::side_panel(palette)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(
                h_flex()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!(
                        "{}{}",
                        variant_name
                            .map(|name| format!("{name} · "))
                            .unwrap_or_default(),
                        if rated { "Rated" } else { "Casual" }
                    ))
                    .child(div().flex_1())
                    .child(widgets::view_toggles(cx)),
            )
            .children(banner.map(|(glyph, title, detail)| {
                widgets::StatusBanner::new(Tone::Plain, icon(glyph), title.into())
                    .announce()
                    // The game's end, once; a dropped connection's banner stays still.
                    .when(
                        online.phase != Phase::Disconnected,
                        widgets::StatusBanner::enter,
                    )
                    .when_some(
                        (!detail.is_empty()).then(|| detail.into()),
                        |banner, value| banner.detail(value),
                    )
                    .when(online.phase == Phase::Disconnected, |banner| {
                        banner.extra(Self::connection_actions(online).into_any_element())
                    })
            }))
            .children(turn_line)
            .children(notices)
            .child(div().flex_1().min_h(px(120.)).child(widgets::moves_list(
                "online-moves",
                widgets::MoveSheet {
                    sans: &sans,
                    shown: ply,
                    first: view::first_move(setup),
                },
                "No moves yet".into(),
                select,
                crate::notation::figurine(cx),
                palette,
            )))
            .child(widgets::move_controls(
                ply,
                moves.len(),
                select,
                widgets::TurnButton::Flip(flip),
                cx,
            ))
            .child(
                div()
                    .pt(px(14.))
                    .border_t_1()
                    .border_color(palette.border)
                    .child(actions),
            )
    }

    /// What waits on a player above the moves: a move to confirm, the first move's deadline, a
    /// draw or takeback offered either way, a gone opponent's claim and a rematch offered.
    fn notices(
        &self,
        online: &OnlineState,
        model: &Model,
        page: WeakEntity<OnlinePage>,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        let playing = online.phase == Phase::Playing;
        let moves = online.moves();
        let setup = online.setup();
        let opponent = model.online_opponent.clone();
        let now = crate::online::now();
        let seconds_until = |at: Option<f64>| at.map(|at| ((at - now) / 1000.).ceil().max(0.));
        let first_move_in = seconds_until(model.first_move_by).filter(|_| playing);
        let claim_in = (playing && model.opponent_gone)
            .then(|| seconds_until(model.claim_at))
            .flatten();
        let draw = model.draw_offer;
        let takeback = model.takeback_offer;
        let mut notices: Vec<AnyElement> = Vec::new();
        if let Some(pending) = self.pending() {
            let mut shown = moves.clone();
            shown.push(pending.uci.clone());
            let san = view::sans(setup, &shown).pop().unwrap_or_default();
            let (confirm, cancel) = (page.clone(), page);
            notices.push(
                offer(
                    "check",
                    format!("Play {san}?"),
                    vec![
                        Button::new("move-confirm")
                            .small()
                            .primary()
                            .label("Confirm")
                            .tooltip("Return")
                            .on_click(move |_, _, cx| {
                                confirm.update(cx, |page, cx| page.confirm_move(cx)).ok();
                            })
                            .into_any_element(),
                        Button::new("move-cancel")
                            .small()
                            .outline()
                            .label("Cancel")
                            .tooltip("Esc")
                            .on_click(move |_, _, cx| {
                                cancel.update(cx, |page, cx| page.cancel_move(cx)).ok();
                            })
                            .into_any_element(),
                    ],
                    palette,
                )
                .into_any_element(),
            );
        }
        if let Some(seconds) = first_move_in {
            notices.push(
                offer(
                    "timer",
                    format!("Move within {seconds}s or the game is aborted"),
                    Vec::new(),
                    palette,
                )
                .into_any_element(),
            );
        }
        let small = |id: &'static str, label: &'static str, primary: bool, run: OnlineAction| {
            Button::new(id)
                .small()
                .when(primary, |button| button.primary())
                .when(!primary, |button| button.outline())
                .label(label)
                .on_click(action(run))
                .into_any_element()
        };
        if playing {
            match draw {
                Offer::Theirs => notices.push(
                    offer(
                        "handshake",
                        format!("{opponent} offers a draw"),
                        vec![
                            small("draw-accept", "Accept", true, OnlineAction::AcceptDraw),
                            small("draw-decline", "Decline", false, OnlineAction::DeclineDraw),
                        ],
                        palette,
                    )
                    .into_any_element(),
                ),
                Offer::Mine => notices.push(
                    offer(
                        "handshake",
                        "You offered a draw".into(),
                        vec![small(
                            "draw-cancel",
                            "Cancel offer",
                            false,
                            OnlineAction::DeclineDraw,
                        )],
                        palette,
                    )
                    .into_any_element(),
                ),
                Offer::None => {}
            }
            match takeback {
                Offer::Theirs => notices.push(
                    offer(
                        "undo-2",
                        format!("{opponent} asks to take back a move"),
                        vec![
                            small("takeback-accept", "Accept", true, OnlineAction::Takeback),
                            small(
                                "takeback-decline",
                                "Decline",
                                false,
                                OnlineAction::DeclineTakeback,
                            ),
                        ],
                        palette,
                    )
                    .into_any_element(),
                ),
                Offer::Mine => notices.push(
                    offer(
                        "undo-2",
                        "Takeback requested".into(),
                        vec![small(
                            "takeback-cancel",
                            "Cancel",
                            false,
                            OnlineAction::DeclineTakeback,
                        )],
                        palette,
                    )
                    .into_any_element(),
                ),
                Offer::None => {}
            }
        }
        if let Some(seconds) = claim_in {
            notices.push(
                offer(
                    "wifi-off",
                    if seconds > 0. {
                        format!("{opponent} left the game. You can claim the win in {seconds}s.")
                    } else {
                        format!("{opponent} left the game")
                    },
                    if seconds > 0. {
                        Vec::new()
                    } else {
                        vec![
                            small(
                                "claim-win",
                                "Claim victory",
                                true,
                                OnlineAction::ClaimVictory,
                            ),
                            small(
                                "claim-draw",
                                "Call it a draw",
                                false,
                                OnlineAction::ClaimDraw,
                            ),
                        ]
                    },
                    palette,
                )
                .into_any_element(),
            );
        }
        if !playing && let Some(rematch) = online.rematch_offer() {
            let (accept, decline) = (rematch.clone(), rematch.clone());
            notices.push(
                offer(
                    "repeat",
                    format!("{} wants a rematch", rematch.opponent.name),
                    vec![
                        Button::new("rematch-accept")
                            .small()
                            .primary()
                            .label("Accept")
                            .on_click(move |_, _, cx| {
                                let challenge = accept.clone();
                                crate::online::handle(cx)
                                    .update(cx, |online, cx| online.accept(&challenge, cx).detach())
                            })
                            .into_any_element(),
                        Button::new("rematch-decline")
                            .small()
                            .outline()
                            .label("Decline")
                            .on_click(move |_, _, cx| {
                                let challenge = decline.clone();
                                crate::online::handle(cx).update(cx, |online, cx| {
                                    online.decline(&challenge, DeclineReason::Generic, cx)
                                })
                            })
                            .into_any_element(),
                    ],
                    palette,
                )
                .into_any_element(),
            );
        }
        notices
    }

    /// The row under the moves: a live game's Berserk, Takeback, Offer draw and Resign or Abort;
    /// a finished one's Rematch, New opponent, Analyse, Export, Tournament and New game. Sharing
    /// the row equally, as the computer's do, wrapping evenly in a narrow panel.
    fn actions(&self, online: &OnlineState, model: &Model, cx: &App) -> Div {
        let playing = online.phase == Phase::Playing;
        let finished = online.phase == Phase::Finished;
        let live = live_actions(online);
        let tournament = model.online_tournament.clone();
        let last_game = model.last_game.is_some();
        if playing {
            h_flex()
                .flex_wrap()
                .justify_center()
                .gap(px(8.))
                .when(live.contains(&LiveAction::Berserk), |row| {
                    row.child(
                        action_button("online-berserk")
                            .warning()
                            .icon(icon("flame"))
                            .label("Berserk")
                            .on_click(action(OnlineAction::Berserk)),
                    )
                })
                // Takeback and Offer draw keep their places, off while they cannot be asked
                // (before the second move, or with an offer waiting above): leaving the row,
                // they let Resign slide under the pointer that had just offered a draw.
                .child(
                    action_button("online-takeback")
                        .outline()
                        .icon(icon("undo-2"))
                        .label("Takeback")
                        .disabled(!live.contains(&LiveAction::Takeback))
                        .on_click(action(OnlineAction::Takeback)),
                )
                .child(
                    action_button("online-draw")
                        .outline()
                        .icon(icon("handshake"))
                        .label("Offer draw")
                        .disabled(!live.contains(&LiveAction::OfferDraw))
                        .on_click(action(OnlineAction::OfferDraw)),
                )
                .when(live.contains(&LiveAction::AddTime), |row| {
                    row.child(
                        action_button("online-add-time")
                            .outline()
                            .icon(icon("timer"))
                            .label("+15 seconds")
                            .on_click(action(OnlineAction::AddTime)),
                    )
                })
                .child(if live.contains(&LiveAction::Resign) {
                    action_button("online-resign")
                        .outline()
                        .danger()
                        .icon(icon("flag"))
                        .label("Resign")
                        .on_click(|_, window, cx| ask_resign(window, cx))
                } else {
                    action_button("online-abort")
                        .outline()
                        .danger()
                        .icon(icon("ban"))
                        .label("Abort")
                        .on_click(action(OnlineAction::Abort))
                })
                .when(online.correspondence(), |row| {
                    row.child(
                        action_button("online-close")
                            .ghost()
                            .icon(icon("x"))
                            .label("Close game")
                            .on_click(|_, _, cx| {
                                crate::online::handle(cx).update(cx, |online, cx| online.stop(cx))
                            }),
                    )
                })
        } else {
            let export = finished.then(|| self.game_export(online, model));
            h_flex()
                .flex_wrap()
                .justify_center()
                .gap(px(8.))
                .when(live.contains(&LiveAction::Rematch), |row| {
                    row.child(
                        action_button("online-rematch")
                            .primary()
                            .icon(icon("repeat"))
                            .label("Rematch")
                            .loading(online.busy)
                            .on_click(|_, _, cx| {
                                crate::online::handle(cx)
                                    .update(cx, |online, cx| online.rematch(cx))
                            }),
                    )
                })
                .when(live.contains(&LiveAction::NewOpponent), |row| {
                    row.child(
                        action_button("online-new-opponent")
                            .outline()
                            .icon(icon("users"))
                            .label("New opponent")
                            .on_click(|_, _, cx| {
                                crate::online::handle(cx)
                                    .update(cx, |online, cx| online.new_opponent(cx))
                            }),
                    )
                })
                .when(live.contains(&LiveAction::Analyse), |row| {
                    row.child(
                        action_button("online-analyse")
                            .outline()
                            .icon(icon("microscope"))
                            .label("Analyse")
                            .on_click(|_, window, cx| analyse(window, cx)),
                    )
                })
                .children(export.map(|export| {
                    crate::export::export_menu(
                        "online-export",
                        &self.exporter,
                        export,
                        Anchor::BottomLeft,
                        true,
                        cx,
                    )
                }))
                .when(finished && !tournament.is_empty(), |row| {
                    let tournament = tournament.clone();
                    row.child(
                        action_button("online-tournament")
                            .outline()
                            .icon(icon("trophy"))
                            .label("Tournament")
                            .on_click(move |_, window, cx| {
                                crate::pages::tournaments::open_tournament(&tournament, window, cx)
                            }),
                    )
                })
                .child(
                    action_button("online-new")
                        .when(last_game, |button| button.outline())
                        .when(!last_game, |button| button.primary())
                        .icon(icon("plus"))
                        .label("New game")
                        .on_click(|_, _, cx| {
                            crate::online::handle(cx).update(cx, |online, cx| online.stop(cx))
                        }),
                )
        }
    }

    fn game_export(&self, online: &OnlineState, model: &Model) -> PlayedGame {
        let setup = online.setup();
        let me = online.account().to_string();
        let opponent = model.online_opponent.clone();
        let (white, black) = if online.color() == Color::White {
            (me, opponent)
        } else {
            (opponent, me)
        };
        PlayedGame {
            ply: Some(online.ply()),
            result: kchess_domain::games::Outcome::from_tag(&model.online_result),
            player: Some(online.color()),
            lichess_id: Some(online.id().to_string()).filter(|id| !id.is_empty()),
            account: Some(model.online_account.clone()),
            ..PlayedGame::new(
                setup.clone(),
                online.moves(),
                online.orientation(),
                white,
                black,
            )
        }
    }
}

/// The finished game on the analysis board, at the move looked at, reviewed (`analyse`).
fn analyse(window: &mut Window, cx: &mut App) {
    let online = crate::online::handle(cx).read(cx);
    let model = online.model();
    let color = online.color();
    let opponent = model.online_opponent.as_str();
    let (white, black) = if color == Color::White {
        ("You", opponent)
    } else {
        (opponent, "You")
    };
    let game = PlayedGame {
        ply: Some(online.ply()),
        player: Some(color),
        lichess_id: Some(model.online_id.clone()),
        account: Some(model.online_account.clone()),
        ..PlayedGame::new(online.setup().clone(), online.moves(), color, white, black)
    };
    kchess_ui_board::analysis::open(
        kchess_ui_board::analysis::Open::Played { game, review: true },
        window,
        cx,
    );
}

/// Why the game's connection is down, from its phase and the kind of failure the core reported.
#[derive(Clone, Copy, PartialEq)]
enum Failure {
    Checking,
    Login,
    Refused,
    Interrupted,
    Elsewhere,
}

impl Failure {
    fn title(self) -> &'static str {
        match self {
            Failure::Checking => "Checking game status",
            Failure::Login => "Sign in again",
            Failure::Refused => "Lichess won’t open this game here",
            Failure::Interrupted => "Connection interrupted",
            Failure::Elsewhere => "Open on another device",
        }
    }
}

fn connection_failure(online: &OnlineState) -> Failure {
    let phase = online
        .model()
        .online_connection
        .as_ref()
        .map(|connection| connection.phase);
    match (phase, online.failure) {
        (Some(OnlinePhase::Checking), _) => Failure::Checking,
        (Some(OnlinePhase::AuthRequired), _) | (_, Some(ErrorKind::Login)) => Failure::Login,
        (_, Some(ErrorKind::Refused | ErrorKind::NotFound)) => Failure::Refused,
        (_, Some(ErrorKind::Elsewhere)) => Failure::Elsewhere,
        _ => Failure::Interrupted,
    }
}

#[cfg(test)]
mod tests {
    use super::{ping_points, ping_stats, signal_from_latency};

    #[test]
    fn the_ping_summary_gives_median_and_spread() {
        assert_eq!(ping_stats(&[]), None);
        assert_eq!(ping_stats(&[80., 120., 101.]), Some((101., 100., 120.)));
        let quality: Vec<usize> = [149., 150., 299., 300., 499., 500.]
            .into_iter()
            .map(signal_from_latency)
            .collect();
        assert_eq!(quality, vec![4, 3, 3, 2, 2, 1]);
    }

    #[test]
    fn the_graph_needs_two_round_trips_and_scales_to_at_least_200_ms() {
        assert!(ping_points(&[50.]).is_empty());
        assert_eq!(ping_points(&[0., 100.]), vec![(0., 1.), (1., 0.5)]);
        assert_eq!(ping_points(&[400., 200.]), vec![(0., 0.), (1., 0.5)]);
    }
}
