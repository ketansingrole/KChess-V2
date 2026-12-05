//! Watch's lists of live games beside the watched one: the followed players' games (a games
//! stream), a TV channel's other games, who is streaming, Lichess's simuls, the boards watched side by side, and
//! the spectators' chat of the watched game.

use super::*;
use crate::board::{BoardState, ChessBoard, Previews};
use kchess_contracts::check::{GameId, GameIds, StreamUsers, TvChannelKey, Username};
use kchess_contracts::types::{
    ChatLine, FEATURED_CHANNEL, GamesUpdate, LiveGame, LiveStreamer, Simul,
};
use kchess_domain::watch_chat::{self, WatchChat};
use kchess_ui_app::loading::Loading;
use kchess_ui_app::log::ResultExt as _;
use std::time::Instant;

/// How often the watched game's chat is looked at, to read it when it is due
/// (`kchess_domain::watch_chat`).
const CHAT_TIMER: Duration = Duration::from_secs(1);
/// The most boards watched side by side.
pub(super) const MOST_BOARDS: usize = 12;
/// The most followed players Lichess streams the games of.
const MOST_STREAMED: usize = 300;
/// Updates of a games stream that came before the core said which stream they are (kept, newest
/// last).
const EARLY_KEPT: usize = 8;
/// The narrowest board of the boards side by side.
const BOARD_MIN: Pixels = px(220.);
const BOARD_GAP: Pixels = px(12.);

/// What the lists of live games hold.
#[derive(Default)]
pub(crate) struct Games {
    /// The followed players' games against each other, from the games stream.
    pub(super) following: Vec<LiveGame>,
    following_session: Option<u64>,
    following_turn: Epoch,
    pub(super) following_error: Option<SharedString>,
    /// The games picked to watch side by side, in the order they were picked.
    pub(super) picked: Vec<String>,
    /// What the boards' stream knows of them.
    pub(super) boards: Vec<LiveGame>,
    boards_session: Option<u64>,
    boards_turn: Epoch,
    /// The boards' stream was asked for and has not answered: games picked meanwhile are added
    /// once it has.
    boards_starting: bool,
    pub(super) boards_error: Option<SharedString>,
    board_previews: Previews,
    early: Vec<GamesUpdate>,
    /// The TV channel's other games.
    pub(super) more: Vec<LiveGame>,
    pub(super) more_load: Loading,
    more_channel: Option<String>,
    more_previews: Previews,
    pub(super) streamers: Vec<LiveStreamer>,
    pub(super) streamers_load: Loading,
    /// Lichess's simuls: those running, then those taking players.
    pub(super) simuls: Vec<Simul>,
    pub(super) simuls_load: Loading,
    /// The watched game's spectator chat, and when to read it again.
    pub(super) chat: WatchChat<ChatLine>,
    /// Reads it when due, though no move comes: a player may think for minutes.
    chat_timer: Option<Task<()>>,
    /// Where the chat's clock starts.
    chat_origin: Option<Instant>,
    /// Finding a player's game to watch: only the latest counts.
    player_lookup: Epoch,
}

/// A small game card: the player at the top, the board (which `open` opens), the player at the
/// bottom and a status line. A channel's earlier games and its other games draw it alike.
#[allow(clippy::too_many_arguments)]
pub(super) fn game_card(
    board_id: ElementId,
    board: Entity<ChessBoard>,
    width: Pixels,
    top: AnyElement,
    bottom: AnyElement,
    status: AnyElement,
    open_label: SharedString,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> Div {
    v_flex()
        .gap(px(4.))
        .p(px(8.))
        .w(width)
        .flex_none()
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.elevated)
        .child(top)
        .child(
            div()
                .id(board_id)
                .test_support()
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(open_label)
                .cursor_pointer()
                .on_click(open)
                .child(div().w_full().h(width - px(16.)).child(board)),
        )
        .child(bottom)
        .child(status)
}

/// A preview of a listed game's position, as White sees it.
fn preview_state(game: &LiveGame) -> Option<BoardState> {
    let fen = game.fen.as_deref()?;
    let variant =
        kchess_domain::variant::Variant::from_lichess(Some(&game.variant)).unwrap_or_default();
    Some(BoardState::preview(
        fen,
        variant,
        Color::White,
        game.last_move.as_deref().filter(|uci| !uci.contains('@')),
    ))
}

/// A listed game's players, "White – Black".
fn pairing(game: &LiveGame) -> String {
    format!("{} – {}", label(&game.white), label(&game.black))
}

/// How a listed game stands: being played, or its result.
fn game_status(game: &LiveGame) -> String {
    if !game.finished {
        return "Playing now".into();
    }
    match game.winner {
        Some(Color::White) => "1–0".into(),
        Some(Color::Black) => "0–1".into(),
        None if matches!(game.status.as_deref(), Some("aborted" | "noStart")) => "Aborted".into(),
        None => "½–½".into(),
    }
}

impl WatchPage {
    /* ── Following: the followed players' games ── */

    /// Follow the games the followed players play against each other, from now on. The list
    /// beside them is also told who is playing anyone (`refresh_presence`).
    pub(super) fn follow_players_games(&mut self, cx: &mut Context<Self>) {
        self.stop_following(cx);
        let names: Vec<String> = crate::accounts::handle(cx)
            .read(cx)
            .tracked()
            .into_iter()
            .map(|friend| friend.username)
            .take(MOST_STREAMED)
            .collect();
        if names.is_empty() || Self::playing_own_game(cx) {
            return;
        }
        let turn = self.games.following_turn.start();
        let asked = cx.global::<AppCore>().request(calls::WatchPlayersGames {
            usernames: StreamUsers(names),
        });
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if !this.games.following_turn.is_current(turn) {
                    // gpui-lints: allow(dropped_failure) a superseded start's failure is nobody's
                    if let Ok(session) = answer {
                        stop_games(Some(session), cx);
                    }
                    return;
                }
                match answer {
                    Ok(session) => {
                        this.games.following_session = Some(session);
                        this.replay_early_games(cx);
                    }
                    Err(cause) => {
                        this.games.following_error =
                            Some(kchess_ui_app::loading::failure("watch", &cause).into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn stop_following(&mut self, cx: &mut Context<Self>) {
        self.games.following_turn.invalidate();
        stop_games(self.games.following_session.take(), cx);
        self.games.following.clear();
        self.games.following_error = None;
    }

    /// A games stream's update: the followed players' games, or the boards'.
    pub(super) fn receive_games(&mut self, update: GamesUpdate, cx: &mut Context<Self>) {
        let ended = update.ended == Some(true);
        if Some(update.session) == self.games.following_session {
            self.games.following = update.games;
            if ended {
                self.games.following_session = None;
                self.games.following_error = Some(
                    update
                        .error
                        .unwrap_or_else(|| "The list stopped updating.".into())
                        .into(),
                );
            }
        } else if Some(update.session) == self.games.boards_session {
            let picked = &self.games.picked;
            self.games.boards = update
                .games
                .into_iter()
                .filter(|game| picked.contains(&game.id))
                .collect();
            for game in &self.games.boards {
                if let Some(state) = preview_state(game) {
                    self.games.board_previews.show(game.id.clone(), state, cx);
                }
            }
            if ended {
                self.games.boards_session = None;
                self.games.boards_error = Some(
                    update
                        .error
                        .unwrap_or_else(|| "The boards stopped updating.".into())
                        .into(),
                );
            }
        } else {
            // Perhaps a stream the core has not answered for yet.
            self.games.early.push(update);
            if self.games.early.len() > EARLY_KEPT {
                self.games.early.remove(0);
            }
            return;
        }
        cx.notify();
    }

    fn replay_early_games(&mut self, cx: &mut Context<Self>) {
        let sessions = [self.games.following_session, self.games.boards_session];
        let early = std::mem::take(&mut self.games.early);
        for update in early {
            if sessions.contains(&Some(update.session)) {
                self.receive_games(update, cx);
            }
        }
    }

    /* ── Boards side by side ── */

    /// Whether `id` is among the boards side by side.
    pub(super) fn on_boards(&self, id: &str) -> bool {
        self.games.picked.iter().any(|picked| picked == id)
    }

    /// Whether another board fits.
    pub(super) fn boards_full(&self) -> bool {
        self.games.picked.len() >= MOST_BOARDS
    }

    /// Watch `id` beside the other boards: added to the open stream, or one opened.
    pub(super) fn add_board(&mut self, id: String, cx: &mut Context<Self>) {
        if self.on_boards(&id) || self.boards_full() {
            return;
        }
        self.games.picked.push(id.clone());
        match self.games.boards_session {
            Some(session) => self.add_to_boards(session, vec![id], cx),
            None if !self.games.boards_starting => self.start_boards(cx),
            None => {}
        }
        cx.notify();
    }

    /// No longer watch `id` beside the others; the last one closes the boards' stream. Lichess's
    /// stream takes games in but never lets one go, so the others reopen it without `id`: kept
    /// in it, removed boards once counted against its limit until no board could be added.
    pub(super) fn remove_board(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.on_boards(id) {
            return;
        }
        self.games.picked.retain(|picked| picked != id);
        self.games.boards.retain(|game| game.id != id);
        self.games.board_previews.remove(&id.to_string());
        if self.games.picked.is_empty() {
            self.stop_boards(cx);
            self.games.boards_error = None;
        } else {
            self.start_boards(cx);
        }
        cx.notify();
    }

    /// Open the boards' stream for the games picked.
    pub(super) fn start_boards(&mut self, cx: &mut Context<Self>) {
        self.stop_boards(cx);
        if self.games.picked.is_empty() || Self::playing_own_game(cx) {
            return;
        }
        self.games.boards_error = None;
        let ids = self.games.picked.clone();
        let turn = self.games.boards_turn.start();
        self.games.boards_starting = true;
        let asked = cx.global::<AppCore>().request(calls::WatchGames {
            ids: GameIds(ids.clone()),
        });
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if !this.games.boards_turn.is_current(turn) {
                    // gpui-lints: allow(dropped_failure) a superseded start's failure is nobody's
                    if let Ok(session) = answer {
                        stop_games(Some(session), cx);
                    }
                    return;
                }
                this.games.boards_starting = false;
                match answer {
                    Ok(session) => {
                        this.games.boards_session = Some(session);
                        this.replay_early_games(cx);
                        // Games picked while it started join it now.
                        let later: Vec<String> = this
                            .games
                            .picked
                            .iter()
                            .filter(|id| !ids.contains(id))
                            .cloned()
                            .collect();
                        if !later.is_empty() {
                            this.add_to_boards(session, later, cx);
                        }
                    }
                    Err(cause) => {
                        this.games.boards_error =
                            Some(kchess_ui_app::loading::failure("watch", &cause).into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_to_boards(&mut self, session: u64, ids: Vec<String>, cx: &mut Context<Self>) {
        let turn = self.games.boards_turn.current();
        let added = cx.global::<AppCore>().request(calls::AddWatchedGames {
            session: Bounded(session),
            ids: GameIds(ids),
        });
        cx.spawn(async move |this, cx| {
            let answer = added.await;
            this.update(cx, |this, cx| {
                if !this.games.boards_turn.is_current(turn) {
                    return;
                }
                if let Err(cause) = answer {
                    this.games.boards_error =
                        Some(kchess_ui_app::loading::failure("watch", &cause).into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn stop_boards(&mut self, cx: &mut Context<Self>) {
        self.games.boards_turn.invalidate();
        self.games.boards_starting = false;
        stop_games(self.games.boards_session.take(), cx);
    }

    /* ── TV: the channel's other games ── */

    /// The channel's best games in progress, beside its featured one.
    pub(super) fn load_more_games(&mut self, channel: &str, cx: &mut Context<Self>) {
        // Shown, or on its way: the page showing again does not ask twice.
        if self.games.more_channel.as_deref() == Some(channel)
            && (!self.games.more.is_empty() || self.games.more_load.busy())
        {
            return;
        }
        self.games.more.clear();
        self.games.more_previews.clear();
        self.games.more_channel = Some(channel.to_string());
        if channel == FEATURED_CHANNEL {
            self.games.more_load.stop();
            return;
        }
        let request = cx.global::<AppCore>().request(calls::TvChannelGames {
            channel: TvChannelKey(channel.to_string()),
        });
        self.games.more_load.load(
            cx,
            "watch",
            |page| &mut page.games.more_load,
            request,
            |page, answer, cx| {
                page.games.more = answer.unwrap_or_default();
                for game in &page.games.more {
                    if let Some(state) = preview_state(game) {
                        page.games.more_previews.show(game.id.clone(), state, cx);
                    }
                }
            },
        );
    }

    /* ── Streamers ── */

    pub(super) fn load_streamers(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::LiveStreamers {});
        self.games.streamers_load.load(
            cx,
            "watch",
            |page| &mut page.games.streamers_load,
            request,
            |page, answer, _| page.games.streamers = answer.unwrap_or_default(),
        );
    }

    /* ── Simuls ── */

    pub(super) fn load_simuls(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::CurrentSimuls {});
        self.games.simuls_load.load(
            cx,
            "watch",
            |page| &mut page.games.simuls_load,
            request,
            |page, answer, _| page.games.simuls = answer.unwrap_or_default(),
        );
    }

    /// Watch a game a list of this tab offers, staying on the tab.
    fn watch_from_list(&mut self, id: &str, cx: &mut Context<Self>) {
        self.stop(cx);
        self.error = None;
        self.watch(Target::Game(id.to_string()), cx);
    }

    /* ── A player's game ── */

    /// Watch the game `name` is playing, as Lichess finds it; says so when they are not playing.
    pub(crate) fn watch_player(&mut self, name: &str, cx: &mut Context<Self>) {
        if !matches!(self.tab, Tab::Streamers | Tab::Simuls | Tab::Friends) {
            self.tab = Tab::Friends;
            crate::prefs::set(
                cx,
                ViewPreference::WatchTab(Some(Tab::Friends.key().into())),
            );
            self.refresh_presence(cx);
            self.follow_players_games(cx);
        }
        self.stop(cx);
        self.error = None;
        let turn = self.games.player_lookup.start();
        let name = name.to_string();
        let found = cx.global::<AppCore>().request(calls::CurrentGame {
            username: Username(name.clone()),
        });
        cx.spawn(async move |this, cx| {
            let answer = found.await;
            this.update(cx, |this, cx| {
                if !this.games.player_lookup.is_current(turn) {
                    return;
                }
                match answer {
                    Ok(game) if game.ongoing => this.watch(Target::Game(game.game_id), cx),
                    Ok(_) => this.error = Some(format!("{name} is not playing now.").into()),
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failure("watch", &cause).into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A lookup of a player's game no longer leads anywhere: something else is watched.
    pub(super) fn forget_player_lookup(&mut self) {
        self.games.player_lookup.invalidate();
    }

    /* ── The watched game's chat ── */

    /// The watched game's frame came: read its spectator chat when the game changes, and on a
    /// timer while it goes on and once it finished (`kchess_domain::watch_chat`).
    pub(super) fn read_chat(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = &self.live.frame else {
            return;
        };
        let (id, finished) = (frame.game_id.clone(), frame.finished);
        let now = self.chat_now(cx);
        let Some(read) = self.games.chat.frame(&id, finished, now) else {
            return;
        };
        self.request_chat(read, cx);
        self.games.chat_timer = Some(kchess_ui_app::timer::every(CHAT_TIMER, cx, |this, cx| {
            let now = this.chat_now(cx);
            if let Some(read) = this.games.chat.tick(now) {
                this.request_chat(read, cx);
            }
            this.games.chat.next_due().is_some()
        }));
    }

    /// Seconds on the chat's clock: the executor's, which tests drive.
    fn chat_now(&mut self, cx: &mut Context<Self>) -> f64 {
        let now = cx.background_executor().now();
        let origin = *self.games.chat_origin.get_or_insert(now);
        now.saturating_duration_since(origin).as_secs_f64()
    }

    fn request_chat(&mut self, read: watch_chat::Read, cx: &mut Context<Self>) {
        let answer = cx.global::<AppCore>().request(calls::GameChat {
            id: GameId(read.game.clone()),
        });
        cx.spawn(async move |this, cx| {
            // The chat is beside the game: a failed read keeps what was shown.
            let lines = answer.await.warn_on_err();
            this.update(cx, |this, cx| {
                if this.games.chat.settle(&read, lines) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn clear_chat(&mut self) {
        self.games.chat.clear();
        self.games.chat_timer = None;
    }

    /// The watched game's spectator chat, when anyone wrote in it.
    pub(super) fn chat_section(&self, palette: &Palette) -> Option<AnyElement> {
        let lines = self.games.chat.lines();
        if lines.is_empty() {
            return None;
        }
        let rows = lines
            .iter()
            .map(|line| widgets::ChatRow {
                user: line.user.clone().into(),
                text: line.text.clone().into(),
                muted: false,
            })
            .collect();
        Some(
            v_flex()
                .gap(px(4.))
                .child(widgets::heading("Chat", palette))
                .child(widgets::chat_log("watch-chat", rows, px(96.), palette).test_support())
                .into_any_element(),
        )
    }

    /* ── Drawing ── */

    /// "Add to boards", or "On the boards" once there.
    fn board_button(&self, id: ElementId, game: &str, cx: &mut Context<Self>) -> Button {
        let on = self.on_boards(game);
        let game = game.to_string();
        Button::new(id)
            .small()
            .ghost()
            .icon(icon("layout-grid"))
            .accessibility_label(if on { "On the boards" } else { "Add to boards" })
            .tooltip(if on { "On the boards" } else { "Add to boards" })
            .disabled(on || self.boards_full() || Self::playing_own_game(cx))
            .on_click(cx.listener(move |this, _, _, cx| this.add_board(game.clone(), cx)))
    }

    /// The Following tab's rows: the followed players' games against each other, then each
    /// followed player Lichess says is playing someone else.
    pub(super) fn following_rows(
        &self,
        playing: Vec<(String, Option<String>)>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        let disabled = Self::playing_own_game(cx);
        let mut rows = Vec::new();
        let names = crate::accounts::handle(cx).read(cx).tracked();
        // Lichess streams ids; the list names players as they are followed.
        let shown = |player: &WatchPlayer| {
            names
                .iter()
                .find(|friend| friend.username.eq_ignore_ascii_case(&player.name))
                .map_or_else(|| player.name.clone(), |friend| friend.username.clone())
        };
        for (index, game) in self.games.following.iter().enumerate() {
            let id = game.id.clone();
            rows.push(
                h_flex()
                    .id(("watch-following-game", index))
                    .test_support()
                    .gap(px(8.))
                    .p(px(8.))
                    .child(icon("swords").size(px(16.)).text_color(palette.text_muted))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(div().truncate().child(shown(&game.white)))
                            .child(div().truncate().child(shown(&game.black))),
                    )
                    .child(self.board_button(("watch-following-board", index).into(), &id, cx))
                    .child(
                        Button::new(("watch-following-watch", index))
                            .small()
                            .primary()
                            .label("Watch")
                            .disabled(disabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.watch(Target::Game(id.clone()), cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        // A player in one of those games is listed once.
        let in_game = |name: &str| {
            self.games.following.iter().any(|game| {
                game.white.name.eq_ignore_ascii_case(name)
                    || game.black.name.eq_ignore_ascii_case(name)
            })
        };
        for (index, (name, game)) in playing
            .into_iter()
            .filter(|(name, _)| !in_game(name))
            .enumerate()
        {
            let watched = name.clone();
            rows.push(
                h_flex()
                    .gap(px(8.))
                    .p(px(8.))
                    .child(icon("swords").size(px(16.)).text_color(palette.text_muted))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                kchess_ui_board::player_search::player_link(
                                    ("watch-friend", index),
                                    name,
                                    palette.primary,
                                )
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .child("Playing now"),
                            ),
                    )
                    .children(game.map(|game| {
                        self.board_button(("watch-friend-board", index).into(), &game, cx)
                    }))
                    .child(
                        Button::new(("watch-friend-game", index))
                            .small()
                            .primary()
                            .label("Watch")
                            .disabled(disabled)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.watch_player(&watched, cx)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// A list beside the watched game whose rows each watch someone's game (Streamers,
    /// Simuls): its heading with a refresh button, the load's error, `empty` when there are no
    /// rows, and the rows.
    #[allow(clippy::too_many_arguments)]
    fn watch_list(
        &self,
        heading: &'static str,
        refresh: (&'static str, &'static str),
        on_refresh: fn(&mut Self, &mut Context<Self>),
        load: &Loading,
        empty: (&'static str, &'static str),
        rows: Vec<WatchRow>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let disabled = Self::playing_own_game(cx);
        let header = h_flex()
            .justify_between()
            .px(px(8.))
            .child(widgets::heading(heading, palette))
            .child(
                Button::new(refresh.0)
                    .ghost()
                    .small()
                    .icon(icon("refresh-cw"))
                    .accessibility_label(refresh.1)
                    .on_click(cx.listener(move |this, _, _, cx| on_refresh(this, cx))),
            );
        let none = rows.is_empty() && !load.busy() && load.error().is_none();
        super::lists::list_card(palette)
            .child(header)
            .children(load.error().cloned().map(|error| {
                div()
                    .px(px(8.))
                    .text_size(px(12.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(none, |card| {
                card.child(
                    div()
                        .id(empty.0)
                        .test_support()
                        .px(px(8.))
                        .child(widgets::hint(empty.1, palette)),
                )
            })
            .child(
                v_flex()
                    .id(SharedString::from(format!("{}-list", rows_id(refresh.0))))
                    .gap(px(2.))
                    .overflow_y_scroll()
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        let WatchRow {
                            id,
                            shown,
                            line,
                            watch,
                        } = row;
                        let enabled = !disabled && watch.is_some();
                        h_flex()
                            .id((id, index))
                            .test_support()
                            .when(watch.is_some(), |row| {
                                row.role(Role::Button)
                                    .keyboard_focus(palette.primary)
                                    .aria_label(format!("Watch {shown}"))
                            })
                            .when(watch.is_none(), |row| {
                                row.aria_label(match &line {
                                    Some(line) => format!("{shown}, {line}"),
                                    None => shown.clone(),
                                })
                            })
                            .gap(px(12.))
                            .p(px(8.))
                            .rounded(radii::BOX)
                            .when(disabled && watch.is_some(), |row| row.opacity(0.6))
                            .when_some(watch.filter(|_| enabled), |row, watch| {
                                row.cursor_pointer()
                                    .pressable(palette)
                                    .on_click(cx.listener(move |this, _, _, cx| match &watch {
                                        Watch::Player(name) => this.watch_player(name, cx),
                                        Watch::Game(id) => this.watch_from_list(id, cx),
                                    }))
                            })
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(shown),
                                    )
                                    .children(line.map(|line| {
                                        div()
                                            .text_size(px(12.))
                                            .text_color(palette.text_muted)
                                            .truncate()
                                            .child(line)
                                    })),
                            )
                    })),
            )
    }

    /// The Streamers tab's list beside the watched game: who is streaming, each one's game a
    /// click away.
    pub(super) fn streamers_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let rows = self
            .games
            .streamers
            .iter()
            .map(|streamer| WatchRow {
                id: "watch-streamer",
                shown: player_label(streamer.title.as_deref(), &streamer.name, None),
                line: streamer
                    .status
                    .clone()
                    .or_else(|| streamer.headline.clone()),
                watch: Some(Watch::Player(streamer.name.clone())),
            })
            .collect();
        self.watch_list(
            "Streaming now",
            ("watch-streamers-refresh", "Refresh streamers"),
            Self::load_streamers,
            &self.games.streamers_load,
            ("watch-streamers-none", "Nobody is streaming right now"),
            rows,
            cx,
            palette,
        )
    }

    /// The Simuls tab's list beside the watched game: the simuls running now, each host's game
    /// a click away, then those still taking players.
    pub(super) fn simuls_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let rows = self
            .games
            .simuls
            .iter()
            .map(|simul| WatchRow {
                id: "watch-simul",
                shown: simul.name.clone(),
                line: Some(simul_line(simul)),
                watch: simul.running.then(|| match &simul.host_game {
                    Some(game) => Watch::Game(game.clone()),
                    None => Watch::Player(simul.host.clone()),
                }),
            })
            .collect();
        self.watch_list(
            "Simuls",
            ("watch-simuls-refresh", "Refresh simuls"),
            Self::load_simuls,
            &self.games.simuls_load,
            ("watch-simuls-none", "No simuls right now"),
            rows,
            cx,
            palette,
        )
    }

    /// TV's "More games": the channel's best games in progress, each watchable.
    pub(super) fn more_games(
        &mut self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        if self.tab != Tab::Tv || self.live.frame.is_none() {
            return None;
        }
        if let Some(error) = self.games.more_load.error().cloned() {
            let channel = self.games.more_channel.clone().unwrap_or_default();
            return Some(
                widgets::retry_line(
                    "watch-more-retry",
                    error,
                    palette.error,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.games.more_channel = None;
                        this.load_more_games(&channel, cx);
                    }),
                )
                .id("watch-more-error")
                .test_support()
                .into_any_element(),
            );
        }
        if self.games.more.is_empty() {
            return None;
        }
        let disabled = Self::playing_own_game(cx);
        let games = self.games.more.clone();
        let cells: Vec<AnyElement> = games
            .iter()
            .enumerate()
            .map(|(index, game)| {
                let board = self.games.more_previews.board(
                    game.id.clone(),
                    || {
                        preview_state(game).unwrap_or_else(|| {
                            BoardState::preview(
                                kchess_domain::rules::INITIAL_FEN,
                                Default::default(),
                                Color::White,
                                None,
                            )
                        })
                    },
                    cx,
                );
                let id = game.id.clone();
                let name = |player: &WatchPlayer| {
                    div()
                        .text_size(px(12.))
                        .truncate()
                        .child(label(player))
                        .into_any_element()
                };
                game_card(
                    ("watch-more-board", index).into(),
                    board,
                    px(190.),
                    name(&game.black),
                    name(&game.white),
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(palette.text_muted)
                                .child(game_status(game)),
                        )
                        .child(self.board_button(("watch-more-add", index).into(), &game.id, cx))
                        .into_any_element(),
                    format!("Watch {}", pairing(game)).into(),
                    cx.listener(move |this, _, _, cx| {
                        if !disabled {
                            this.watch(Target::Game(id.clone()), cx)
                        }
                    }),
                    palette,
                )
                .into_any_element()
            })
            .collect();
        Some(
            v_flex()
                .gap(px(12.))
                .child(widgets::heading("More games", palette))
                .child(h_flex().flex_wrap().gap(px(14.)).children(cells))
                .into_any_element(),
        )
    }

    /// The Boards tab: the games picked, side by side, each one's board and result.
    pub(super) fn boards_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let mut body = v_flex().gap(px(12.));
        if let Some(error) = self.games.boards_error.clone() {
            body = body.child(
                widgets::retry_line(
                    "watch-boards-retry",
                    error,
                    palette.error,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.start_boards(cx)),
                )
                .id("watch-boards-error")
                .test_support(),
            );
        }
        if self.games.picked.is_empty() {
            return body
                .child(widgets::card(palette).child(widgets::empty_state(
                    icon("layout-grid"),
                    "Add games from Following or TV to watch them side by side",
                    None,
                    palette,
                )))
                .into_any_element();
        }
        let width = self.layout.width(window) - side_padding(window) * 2.;
        let (count, cell_width) = widgets::columns(width, BOARD_MIN, BOARD_GAP);
        let picked = self.games.picked.clone();
        let cells: Vec<AnyElement> = picked
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let game = self
                    .games
                    .boards
                    .iter()
                    .find(|game| game.id == *id)
                    .cloned();
                let board = self.games.board_previews.board(
                    id.clone(),
                    || {
                        game.as_ref().and_then(preview_state).unwrap_or_else(|| {
                            BoardState::preview(
                                kchess_domain::rules::INITIAL_FEN,
                                Default::default(),
                                Color::White,
                                None,
                            )
                        })
                    },
                    cx,
                );
                let name = |side: Color| {
                    div()
                        .text_size(px(12.))
                        .truncate()
                        .child(game.as_ref().map_or_else(String::new, |game| {
                            label(player_of(&game.white, &game.black, side))
                        }))
                        .into_any_element()
                };
                let status = game
                    .as_ref()
                    .map_or_else(|| "Connecting…".into(), game_status);
                let open = id.clone();
                let removed = id.clone();
                game_card(
                    ("watch-board", index).into(),
                    board,
                    cell_width,
                    name(Color::Black),
                    name(Color::White),
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .id(("watch-board-status", index))
                                .test_support()
                                .text_size(px(12.))
                                .text_color(palette.text_muted)
                                .child(status),
                        )
                        .child(
                            Button::new(("watch-board-remove", index))
                                .small()
                                .ghost()
                                .icon(icon("x"))
                                .accessibility_label("Remove board")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_board(&removed, cx)
                                })),
                        )
                        .into_any_element(),
                    game.as_ref()
                        .map_or_else(
                            || "Watch game".into(),
                            |game| format!("Watch {}", pairing(game)),
                        )
                        .into(),
                    cx.listener(move |this, _, _, cx| this.watch_game(&open, cx)),
                    palette,
                )
                .into_any_element()
            })
            .collect();
        let mut cells = cells.into_iter().peekable();
        let mut rows = Vec::new();
        while cells.peek().is_some() {
            rows.push(h_flex().gap(BOARD_GAP).children(cells.by_ref().take(count)));
        }
        body.children(rows).into_any_element()
    }
}

/// `stopGames` for `session` alone, if there is one.
pub(crate) fn stop_games(session: Option<u64>, cx: &mut App) {
    let Some(session) = session else {
        return;
    };
    let stopping = cx.global::<AppCore>().request(calls::StopGames {
        session: Bounded(session),
    });
    cx.background_spawn(async move {
        if let Err(cause) = stopping.await {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "watch",
                &format!("stopping games failed: {}", cause.message),
            );
        }
    })
    .detach();
}

/// What a row of a list of people's games watches.
enum Watch {
    /// The game this player is playing, as Lichess finds it when the row is clicked.
    Player(String),
    Game(String),
}

/// A row of `watch_list`: who, a line under it, and what clicking it watches (nothing for a row
/// that only informs).
struct WatchRow {
    id: &'static str,
    shown: String,
    line: Option<String>,
    watch: Option<Watch>,
}

/// "watch-streamers" from "watch-streamers-refresh": the list's own id.
fn rows_id(refresh: &'static str) -> &'static str {
    refresh.strip_suffix("-refresh").unwrap_or(refresh)
}

/// A simul's line: its host's rating, its variants, and its games or the players waiting and
/// when it starts.
fn simul_line(simul: &Simul) -> String {
    let mut parts = Vec::new();
    if let Some(rating) = simul.host_rating {
        parts.push(rating.to_string());
    }
    if !simul.variants.is_empty() {
        parts.push(simul.variants.join(", "));
    }
    if simul.running {
        parts.push(match simul.pairings {
            1 => "1 game".to_string(),
            games => format!("{games} games"),
        });
    } else {
        parts.push(match simul.applicants {
            1 => "1 waiting".to_string(),
            waiting => format!("{waiting} waiting"),
        });
        if let Some(at) = simul.starts_at {
            parts.push(format!(
                "starts {}",
                crate::dates::local_format(at as f64, "%b %-d, %-I:%M %p")
            ));
        }
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::{game_status, pairing};
    use kchess_contracts::types::{LiveGame, WatchPlayer};
    use shakmaty::Color;

    fn game(finished: bool, winner: Option<Color>, status: &str) -> LiveGame {
        LiveGame {
            id: "abcdefgh".into(),
            white: WatchPlayer {
                name: "Ada".into(),
                title: Some("GM".into()),
                rating: Some(2700.0),
            },
            black: WatchPlayer {
                name: "Bo".into(),
                ..WatchPlayer::default()
            },
            variant: "standard".into(),
            speed: None,
            finished,
            status: Some(status.into()),
            winner,
            fen: None,
            last_move: None,
        }
    }

    #[test]
    fn a_listed_game_says_how_it_stands() {
        assert_eq!(game_status(&game(false, None, "started")), "Playing now");
        assert_eq!(game_status(&game(true, Some(Color::White), "mate")), "1–0");
        assert_eq!(
            game_status(&game(true, Some(Color::Black), "resign")),
            "0–1"
        );
        assert_eq!(game_status(&game(true, None, "draw")), "½–½");
        assert_eq!(game_status(&game(true, None, "aborted")), "Aborted");
        assert_eq!(pairing(&game(false, None, "started")), "GM Ada (2700) – Bo");
    }
}
