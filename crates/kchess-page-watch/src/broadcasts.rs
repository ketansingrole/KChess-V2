//! Watch → Broadcasts: the tournaments Lichess
//! relays, searchable; a tournament's rounds and boards with their clocks; one board followed
//! move by move, and Analyse.

use crate::loading::Loading;
use crate::prefs::ViewPreference;
use futures::FutureExt as _;
use kchess_contracts::calls;
use kchess_contracts::check::{BroadcastQuery, LichessId, Username};
use kchess_contracts::types::{
    BroadcastAlert, BroadcastGame, BroadcastSection, BroadcastSummary, BroadcastTourDetail,
    BroadcastUpdate,
};
use kchess_domain::training::clock::format_clock;
use kchess_domain::variant::Setup;
use kchess_ui_app::live::Live;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shakmaty::Color;

use super::broadcast_engine::BroadcastEngine;
use super::{Pending, WatchPage, label, origin_of, player_of};
use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::tree::format_eval;
use crate::game::view;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, Choice, KeyboardFocus as _, Side, Tone};
use kchess_ui::icon;
use kchess_ui_board::analysis::Opening;
use kchess_ui_nav::play_layout::{LAYOUT_GAP, PANEL_MAX, PANEL_MIN, side_padding};

mod organise;
mod tour;

use organise::{ALL_ROUNDS, Directory, Filter};
use tour::{TourTab, TourTabs};

/// A broadcast card's narrowest: the cards of a row share the page's width.
const CARD_MIN: Pixels = px(240.);
const GRID_GAP: Pixels = px(12.);
/// A finished broadcast's row's narrowest, and the width of its cover.
const ROW_MIN: Pixels = px(320.);
const ROW_GAP: Pixels = px(8.);
const THUMB_WIDTH: Pixels = px(64.);
/// A round's board's narrowest, its names and result included.
const CELL_MIN: Pixels = px(190.);

/// Typing pauses this long before a search is sent.
const SEARCH_DELAY: Duration = Duration::from_millis(350);

/// A board's clocks as the last update left them; the side to move's runs.
#[derive(Clone, Copy)]
struct Clocks {
    white: Option<f64>,
    black: Option<f64>,
    ticking: Option<Color>,
    at: Instant,
}

impl Clocks {
    /// Milliseconds left for `color`.
    fn remaining(&self, color: Color) -> Option<f64> {
        let base = if color == Color::White {
            self.white
        } else {
            self.black
        }? * 1000.;
        let elapsed = if self.ticking == Some(color) {
            self.at.elapsed().as_secs_f64() * 1000.
        } else {
            0.
        };
        Some((base - elapsed).max(0.))
    }

    fn pause(&mut self) {
        let Some(color) = self.ticking else {
            return;
        };
        let left = self.remaining(color).map(|ms| ms / 1000.);
        match color {
            Color::White => self.white = left,
            Color::Black => self.black = left,
        }
        self.ticking = None;
        self.at = Instant::now();
    }
}

/// "Live", "Finished", "in 20 min", or the day it starts.
fn timing(item: &BroadcastSummary, now: f64) -> String {
    if item.ongoing {
        return "Live".into();
    }
    if item.section == BroadcastSection::Past {
        return "Finished".into();
    }
    let Some(starts) = item.starts_at.map(|at| at as f64) else {
        return "Upcoming".into();
    };
    let minutes = ((starts - now) / 60_000.).ceil();
    if minutes <= 0. {
        "Starting soon".into()
    } else if minutes < 60. {
        format!("in {minutes} min")
    } else if minutes < 24. * 60. {
        format!("in {} hours", (minutes / 60.).ceil())
    } else {
        crate::dates::local_format(starts, "%b %-d, %-I:%M %p")
    }
}

/// The line under the search box and whether it is a wait: searching, loading the list, or no
/// result for a search that did not fail (a failure shows its own message).
fn status_line(
    searching: bool,
    search_busy: bool,
    load_busy: bool,
    no_results: bool,
    search_failed: bool,
) -> Option<(&'static str, bool)> {
    let waiting = search_busy || load_busy;
    if search_busy {
        Some(("Searching…", waiting))
    } else if !searching && load_busy {
        Some(("Loading broadcasts…", waiting))
    } else if searching && no_results && !search_failed {
        Some(("No broadcasts found", waiting))
    } else {
        None
    }
}

/// The tour's grid shows evaluation bars: turned on, and engine help allowed.
pub(super) fn grid_evaluations(cx: &App) -> bool {
    crate::prefs::get(cx)
        .broadcast_grid_evaluations
        .unwrap_or(true)
        && super::broadcast_engine::assistance(cx)
}

/// The list's load failure shows (with its retry) on the directory, not over a search's results.
fn shows_load_error(searching: bool, load_failed: bool) -> bool {
    !searching && load_failed
}

fn result_text(game: &BroadcastGame) -> String {
    if game.ongoing {
        return "Live".into();
    }
    match game.result.as_str() {
        "1-0" => "White won · 1–0".into(),
        "0-1" => "Black won · 0–1".into(),
        "1/2-1/2" => "Draw · ½–½".into(),
        other => other.to_string(),
    }
}

pub(super) fn setup_of(game: &BroadcastGame) -> Setup {
    Setup::standard_at(&game.start_fen)
}

pub(crate) struct Broadcasts {
    list: Option<Vec<BroadcastSummary>>,
    /// `list`'s load.
    pub(super) loading: Loading,
    pub(super) query: Entity<InputState>,
    pub(super) results: Vec<BroadcastSummary>,
    /// The search for `query`: a later one replaces it.
    searching: Loading,
    pub(super) tour: Option<BroadcastTourDetail>,
    /// The broadcasts the player is alerted to when a round starts (the core's), read again
    /// whenever this window, another one or the core's watch changes them. Only the latest read
    /// counts, and an alert set here makes the reads before it out of date: a read asked before
    /// the bell was pressed, answered after it, once turned the alert back off.
    pub(super) alerts: Entity<Live<calls::BroadcastAlerts>>,
    /// Why the last change of an alert failed.
    alert_error: Option<String>,
    _alerts_seen: Subscription,
    round: String,
    round_select: Entity<SelectState<Vec<Choice>>>,
    /// The round's boards in the order they first came, by id.
    pub(super) games: Vec<BroadcastGame>,
    clocks: HashMap<String, Clocks>,
    pub selected: String,
    /// The tournament and board the last swipe back left (no board: the tournament itself), to
    /// return to going forward while nothing else changed since.
    redo: Option<(String, String)>,
    ended: bool,
    ply: Option<usize>,
    pub(super) orientation: Color,
    board: Entity<ChessBoard>,
    /// Stockfish on the board followed and the grid's estimates.
    pub(super) engine: BroadcastEngine,
    previews: crate::board::Previews,
    /// The open tournament's Players and Standings tabs.
    tabs: TourTabs,
    /// The lists beyond the featured one, and what the account runs.
    directory: Directory,
    _search: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Broadcasts {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<WatchPage>) -> Broadcasts {
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search broadcasts, or @name for a creator's")
        });
        let round_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let alerts = Live::new(calls::BroadcastAlerts {}, "watch", cx);
        let subscriptions = vec![
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.search(cx);
                }
            }),
            cx.subscribe_in(
                &round_select,
                window,
                |this, _, event: &SelectEvent<Vec<Choice>>, window, cx| {
                    if let SelectEvent::Confirm(Some(round)) = event
                        && *round != this.broadcasts.round.as_str()
                    {
                        this.open_round(round.to_string(), String::new(), window, cx);
                    }
                },
            ),
        ];
        Broadcasts {
            list: None,
            loading: Loading::default(),
            query,
            results: Vec::new(),
            searching: Loading::default(),
            tour: None,
            _alerts_seen: cx.observe(&alerts, |_, _, cx| cx.notify()),
            alerts,
            alert_error: None,
            round: String::new(),
            round_select,
            games: Vec::new(),
            clocks: HashMap::new(),
            selected: String::new(),
            redo: None,
            ended: false,
            ply: None,
            orientation: Color::White,
            board: cx.new(|_| {
                ChessBoard::new(BoardState::shown(
                    "8/8/8/8/8/8/8/8 w",
                    kchess_domain::variant::Variant::Standard,
                    Color::White,
                    None,
                ))
            }),
            previews: Default::default(),
            engine: BroadcastEngine::new(window, cx),
            tabs: TourTabs::default(),
            directory: Directory::default(),
            _search: None,
            _subscriptions: subscriptions,
        }
    }

    /// Some clock is running.
    pub(crate) fn ticking(&self) -> bool {
        self.clocks.values().any(|clock| clock.ticking.is_some())
    }

    pub(crate) fn pause_clocks(&mut self) {
        for clock in self.clocks.values_mut() {
            clock.pause();
        }
    }

    /// The open tournament's round, to stream again after a tab switch or a return to the page.
    pub(crate) fn resumable(&self) -> Option<String> {
        (self.tour.is_some() && !self.round.is_empty()).then(|| self.round.clone())
    }

    pub(super) fn current(&self) -> Option<&BroadcastGame> {
        self.games.iter().find(|game| game.id == self.selected)
    }

    /// A round's update: new boards and moves; an error once it ends badly.
    pub(crate) fn update(&mut self, update: &BroadcastUpdate) -> Option<String> {
        let ended = update.ended == Some(true);
        for game in &update.games {
            let id = game.id.clone();
            let previous = self.games.iter().position(|g| g.id == game.id);
            let changed = previous.is_none_or(|index| {
                let old = &self.games[index];
                old.fen != game.fen
                    || old.white_clock != game.white_clock
                    || old.black_clock != game.black_clock
                    || old.ongoing != game.ongoing
            });
            // Repeated PGNs must not reset a clock that is already counting down.
            if changed {
                let moving = game.ongoing && !game.moves.is_empty() && !ended;
                self.clocks.insert(
                    id.clone(),
                    Clocks {
                        white: game.white_clock,
                        black: game.black_clock,
                        ticking: moving.then_some(kchess_domain::rules::fen_turn(&game.fen)),
                        at: Instant::now(),
                    },
                );
                self.previews.remove(&id);
            }
            match previous {
                Some(index) => self.games[index] = game.clone(),
                None => self.games.push(game.clone()),
            }
        }
        if ended {
            self.pause_clocks();
            self.ended = true;
            return update.error.clone();
        }
        None
    }

    pub(super) fn shown_ply(&self) -> usize {
        let count = self.current().map_or(0, |game| game.moves.len());
        self.ply.unwrap_or(count).min(count)
    }

    pub(super) fn redraw(&mut self, cx: &mut App) {
        let Some(game) = self.current().cloned() else {
            return;
        };
        let moves = &game.moves;
        let ply = self.shown_ply();
        let mut state = if self.engine.variation_base.is_some() {
            let history = self.history();
            view::board_state(
                &setup_of(&game),
                &history,
                history.len(),
                self.orientation,
                None,
            )
        } else if ply < moves.len() {
            view::board_state(&setup_of(&game), moves, ply, self.orientation, None)
        } else {
            BoardState::shown(
                &game.fen,
                kchess_domain::variant::Variant::Standard,
                self.orientation,
                game.last_move.as_deref(),
            )
        };
        state.arrows = self.engine_arrows(cx);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
    }

    /// The open board's move shown and how many there are.
    pub(crate) fn steps(&self) -> Option<(usize, usize)> {
        let game = self.current()?;
        Some((self.shown_ply(), game.moves.len()))
    }

    /// Show the open board's position after `ply` moves: the last follows the game.
    pub(crate) fn go_to(&mut self, ply: usize, cx: &mut App) {
        let Some((_, count)) = self.steps() else {
            return;
        };
        self.return_to_game();
        self.ply = (ply < count).then_some(ply);
        self.redraw(cx);
    }

    fn select_game(&mut self, id: String, cx: &mut App) {
        self.redo = None;
        self.return_to_game();
        self.selected = id;
        self.ply = None;
        self.redraw(cx);
    }

    fn preview(&mut self, game: &BroadcastGame, cx: &mut App) -> Entity<ChessBoard> {
        let state = || {
            BoardState::preview(
                &game.fen,
                Default::default(),
                Color::White,
                game.last_move.as_deref(),
            )
        };
        self.previews.board(game.id.clone(), state, cx)
    }

    /// The alerts as last read.
    fn alerts<'a>(&self, cx: &'a App) -> &'a [BroadcastAlert] {
        self.alerts.read(cx).value().map_or(&[], Vec::as_slice)
    }

    /// Whether every round of `tour` is alerted.
    fn alerted_tour(&self, tour: &str, cx: &App) -> bool {
        self.alerts(cx)
            .iter()
            .any(|alert| alert.tour_id == tour && alert.round_id.is_none())
    }

    /// Whether any round of `tour` is alerted.
    fn alerted_any(&self, tour: &str, cx: &App) -> bool {
        self.alerts(cx).iter().any(|alert| alert.tour_id == tour)
    }

    /// Whether `round` of `tour` is alerted, alone or with every round.
    fn alerted_round(&self, tour: &str, round: &str, cx: &App) -> bool {
        self.alerts(cx)
            .iter()
            .any(|alert| alert.covers(tour, round))
    }

    pub(crate) fn load(&mut self, cx: &mut Context<WatchPage>) {
        if self.loading.busy() {
            return;
        }
        let call = cx
            .global::<AppCore>()
            .request(calls::Broadcasts { query: None });
        self.loading.load(
            cx,
            "watch",
            |this: &mut WatchPage| &mut this.broadcasts.loading,
            call,
            |this, answer, _| {
                if let Ok(list) = answer {
                    this.broadcasts.list = Some(list);
                }
            },
        );
    }
}

impl WatchPage {
    /// The broadcasts the player is alerted to, afresh.
    pub(super) fn load_alerts(&mut self, cx: &mut Context<Self>) {
        self.broadcasts
            .alerts
            .update(cx, |live, cx| live.refresh(cx));
    }

    /// Alert the player (`on`) or no longer when `tour`'s rounds start: every round, or `round`.
    pub(super) fn set_alert(
        &mut self,
        tour: String,
        round: Option<String>,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let call = cx.global::<AppCore>().request(calls::SetBroadcastAlert {
            tour_id: LichessId(tour),
            on,
            round_id: round.map(LichessId),
        });
        self.broadcasts.alert_error = None;
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            // The page may have closed meanwhile.
            this.update(cx, |this, cx| {
                match answer {
                    // Newer than every read asked before it.
                    Ok(alerts) => this
                        .broadcasts
                        .alerts
                        .update(cx, |live, cx| live.adopt(alerts, cx)),
                    Err(cause) => {
                        this.broadcasts.alert_error = Some(crate::loading::failure("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A broadcast's bell: on while any of its rounds is alerted; it turns every round's alert
    /// on, or every one off.
    fn alert_bell(&self, id: ElementId, tour: &str, cx: &mut Context<Self>) -> Button {
        let on = self.broadcasts.alerted_any(tour, cx);
        let tour = tour.to_string();
        Button::new(id)
            .ghost()
            .small()
            .icon(icon(if on { "bell-ring" } else { "bell" }))
            .accessibility_label(if on {
                "Stop round alerts"
            } else {
                "Alert me when a round starts"
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                // The bell sits on the card, which opens the broadcast.
                cx.stop_propagation();
                this.set_alert(tour.clone(), None, !on, cx);
            }))
    }

    /// The round list's bell: alerts for every round, or for chosen rounds still to come.
    fn round_alerts(
        &self,
        tour: &BroadcastTourDetail,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = tour.id.clone();
        let every = self.broadcasts.alerted_tour(&id, cx);
        let any = self.broadcasts.alerted_any(&id, cx);
        let rounds: Vec<(String, String, bool)> = tour
            .rounds
            .iter()
            .filter(|round| !round.finished && !round.ongoing)
            .map(|round| {
                let on = self.broadcasts.alerted_round(&id, &round.id, cx);
                (round.id.clone(), round.name.clone(), on)
            })
            .collect();
        let page = cx.entity().downgrade();
        Button::new("broadcast-alerts")
            .ghost()
            .small()
            .icon(icon(if any { "bell-ring" } else { "bell" }))
            .accessibility_label("Round alerts")
            .dropdown_menu(move |menu, _, _| {
                let alert = |round: Option<String>, on: bool| {
                    let (page, tour) = (page.clone(), id.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        page.update(cx, |this, cx| {
                            this.set_alert(tour.clone(), round.clone(), on, cx)
                        })
                        .ok();
                    }
                };
                let mut menu = menu.item(
                    PopupMenuItem::new("Every round")
                        .checked(every)
                        .on_click(alert(None, !every)),
                );
                if !rounds.is_empty() {
                    menu = menu.separator();
                }
                for (round, name, on) in &rounds {
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(*on)
                            .on_click(alert(Some(round.clone()), !on)),
                    );
                }
                menu
            })
    }

    /// The alerts the player set, each with its remove button: above the listings while any.
    fn alert_list(&self, width: Pixels, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let (count, row_width) = widgets::columns(width, ROW_MIN, ROW_GAP);
        // Copied: each row's button borrows the page's context.
        let alerts = self.broadcasts.alerts(cx).to_vec();
        let mut rows = alerts
            .iter()
            .enumerate()
            .map(|(index, alert)| {
                let tour = alert.tour_id.clone();
                let (remove_tour, remove_round) = (alert.tour_id.clone(), alert.round_id.clone());
                h_flex()
                    .id(("broadcast-alert", index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(alert.tour_name.clone())
                    .w(row_width)
                    .flex_none()
                    .gap(px(12.))
                    .py(px(6.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .cursor_pointer()
                    .pressable_card(palette)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_tour(tour.clone(), window, cx)
                    }))
                    .child(
                        icon("bell-ring")
                            .size(px(16.))
                            .flex_none()
                            .text_color(palette.text_muted),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(alert.tour_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .truncate()
                                    .child(
                                        alert
                                            .round_name
                                            .clone()
                                            .unwrap_or_else(|| "Every round".into()),
                                    ),
                            ),
                    )
                    .child(
                        Button::new(("broadcast-alert-remove", index))
                            .ghost()
                            .small()
                            .icon(icon("x"))
                            .accessibility_label(format!("Remove alert for {}", alert.tour_name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_alert(
                                    remove_tour.clone(),
                                    remove_round.clone(),
                                    false,
                                    cx,
                                );
                            })),
                    )
                    .into_any_element()
            })
            .peekable();
        let mut lines = Vec::new();
        while rows.peek().is_some() {
            lines.push(h_flex().gap(ROW_GAP).children(rows.by_ref().take(count)));
        }
        v_flex()
            .gap(px(12.))
            .child(widgets::heading("Alerts", palette))
            .child(v_flex().gap(ROW_GAP).children(lines))
            .into_any_element()
    }

    /// A search, once typing pauses.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        let query = broadcasts.query.read(cx).value().trim().to_string();
        broadcasts.results.clear();
        cx.notify();
        if query.is_empty() {
            broadcasts.searching.stop();
            broadcasts._search = None;
            return;
        }
        broadcasts.directory.creator = None;
        self.find(query, 1, SEARCH_DELAY, cx);
    }

    /// Page `page` of a creator's broadcasts the search shows.
    fn search_page(&mut self, page: u32, cx: &mut Context<Self>) {
        let query = self.broadcasts.query.read(cx).value().trim().to_string();
        self.find(query, page, Duration::ZERO, cx);
    }

    /// Broadcasts named by `query`, or made by "@name" (page `page` of theirs), after `delay`.
    fn find(&mut self, query: String, page: u32, delay: Duration, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        let turn = broadcasts.searching.start();
        let core = cx.global::<AppCore>().clone();
        let creator = query.strip_prefix('@').map(|name| name.trim().to_string());
        broadcasts._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let answer = match &creator {
                Some(name) => core
                    .request(calls::UserBroadcasts {
                        username: Username(name.clone()),
                        page: Some(kchess_contracts::check::Bounded(u64::from(page))),
                    })
                    .await
                    .map(|page| (page.items.clone(), Some(page))),
                None => core
                    .request(calls::Broadcasts {
                        query: Some(BroadcastQuery(query)),
                    })
                    .await
                    .map(|found| (found, None)),
            };
            this.update(cx, |this, cx| {
                let broadcasts = &mut this.broadcasts;
                if !broadcasts.searching.settle(turn, "watch", &answer) {
                    return;
                }
                if let Ok((found, page)) = answer {
                    broadcasts.results = found;
                    broadcasts.directory.creator = creator.zip(page);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The broadcast round being followed, for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn broadcast_round(&self) -> String {
        self.broadcasts.round.clone()
    }

    /// Whether the account runs the open tournament, so its menu offers the organiser's tools,
    /// for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn organises_broadcast(&self, cx: &App) -> bool {
        self.broadcasts
            .tour
            .as_ref()
            .is_some_and(|tour| self.broadcasts.directory.owns(&tour.id, cx))
    }

    /// The broadcast board open, for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn broadcast_board(&self) -> String {
        self.broadcasts.selected.clone()
    }

    /// The tournament, at its default round (or the live one, or the last).
    fn open_tour(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tour_at(id, None, String::new(), window, cx);
    }

    /// The tournament at `round` when it has that round (a link's), with `game` selected.
    pub(super) fn open_tour_at(
        &mut self,
        id: String,
        wanted: Option<String>,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.broadcasts.redo = None;
        self.broadcasts.tabs.reset();
        self.stop(cx);
        self.check_owner(cx);
        let epoch = self.epoch.current();
        let call = cx
            .global::<AppCore>()
            .request(calls::BroadcastTour { id: LichessId(id) });
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.epoch.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(tour) => {
                        let linked = wanted
                            .as_ref()
                            .and_then(|wanted| tour.rounds.iter().find(|r| r.id == *wanted));
                        let round = linked
                            .or_else(|| kchess_games::broadcast::opening_round(&tour))
                            .map(|r| r.id.clone());
                        let linked = linked.is_some();
                        // Every live round at once, while there is more than none.
                        let all = tour
                            .rounds
                            .iter()
                            .any(|r| r.ongoing)
                            .then(|| Choice::new(ALL_ROUNDS, "All live rounds"));
                        let items: Vec<Choice> = all
                            .into_iter()
                            .chain(tour.rounds.iter().map(|r| {
                                let state = if r.ongoing {
                                    " · live"
                                } else if r.finished {
                                    ""
                                } else {
                                    " · upcoming"
                                };
                                Choice::new(r.id.clone(), format!("{}{state}", r.name))
                            }))
                            .collect();
                        this.broadcasts
                            .round_select
                            .update(cx, |select, cx| select.set_items(items, window, cx));
                        this.broadcasts.tour = Some(tour);
                        if let Some(round) = round {
                            let game = if linked { game.clone() } else { String::new() };
                            this.open_round(round, game, window, cx);
                        }
                    }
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

    /// A round's live feed; `game` stays selected once its board arrives.
    pub(super) fn open_round(
        &mut self,
        round: String,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target = None;
        let broadcasts = &mut self.broadcasts;
        broadcasts.round = round.clone();
        broadcasts.games.clear();
        broadcasts.clocks.clear();
        broadcasts.previews.clear();
        broadcasts.selected = game;
        broadcasts.ply = None;
        broadcasts.ended = false;
        let shown = SharedString::from(round.clone());
        broadcasts.round_select.update(cx, |select, cx| {
            select.set_selected_value(&shown, window, cx)
        });
        // Every live round: the tournament's, or its group's, in one feed.
        let whole = (round == ALL_ROUNDS).then(|| {
            let tour = broadcasts.tour.as_ref();
            (
                tour.map(|tour| tour.id.clone()).unwrap_or_default(),
                tour.and_then(|tour| tour.group.as_ref())
                    .map(|group| LichessId(group.id.clone())),
            )
        });
        self.start_feed(
            Pending::Round,
            move |core| match whole {
                Some((tour, group)) => core
                    .request(calls::WatchBroadcastTour {
                        tour_id: LichessId(tour),
                        group_id: group,
                    })
                    .boxed_local(),
                None => core
                    .request(calls::WatchBroadcast {
                        round_id: LichessId(round),
                    })
                    .boxed_local(),
            },
            |this, session, cx| {
                this.round_session = Some(session);
                this.replay_early(cx);
                this.broadcasts.redraw(cx);
            },
            |_| {},
            cx,
        );
    }

    pub(super) fn leave_tour(&mut self, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        broadcasts.redo = None;
        broadcasts.tabs.reset();
        broadcasts.tour = None;
        broadcasts.round.clear();
        // No board stays selected: its keys belong to the tour just left.
        broadcasts.selected.clear();
        broadcasts.games.clear();
        broadcasts.clocks.clear();
        broadcasts.ended = false;
        self.stop(cx);
    }

    /// A swipe steps out of a broadcast's board, then its tournament, before leaving the page;
    /// forward returns to what it left while that is still there.
    pub(crate) fn can_step(&self, direction: kchess_ui_nav::swipe::Direction) -> bool {
        if self.tab != super::Tab::Broadcasts {
            return false;
        }
        let broadcasts = &self.broadcasts;
        if direction < 0 {
            return !broadcasts.selected.is_empty() || broadcasts.tour.is_some();
        }
        match &broadcasts.redo {
            Some((tour, game)) if !game.is_empty() => {
                broadcasts.tour.as_ref().map(|t| t.id.as_str()) == Some(tour.as_str())
                    && broadcasts.selected.is_empty()
                    && broadcasts.games.iter().any(|g| g.id == *game)
            }
            Some(_) => broadcasts.tour.is_none(),
            None => false,
        }
    }

    pub(crate) fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tour_id = |broadcasts: &Broadcasts| {
            broadcasts
                .tour
                .as_ref()
                .map(|tour| tour.id.clone())
                .unwrap_or_default()
        };
        if direction < 0 {
            let tour = tour_id(&self.broadcasts);
            if !self.broadcasts.selected.is_empty() {
                let game = std::mem::take(&mut self.broadcasts.selected);
                self.broadcasts.redo = Some((tour, game));
            } else if self.broadcasts.tour.is_some() {
                self.leave_tour(cx);
                self.broadcasts.redo = Some((tour, String::new()));
            }
        } else if let Some((tour, game)) = self.broadcasts.redo.take() {
            if game.is_empty() {
                self.open_tour(tour, window, cx);
            } else {
                self.broadcasts.select_game(game, cx);
            }
        }
        cx.notify();
    }

    /// Back, the tournament's name and its round, beside the tabs while a tournament is open.
    pub(super) fn broadcasts_toolbar(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let tour = self.broadcasts.tour.as_ref()?;
        let rounds = tour.rounds.len();
        Some(
            h_flex()
                .gap(px(8.))
                .child(
                    Button::new("broadcast-back")
                        .ghost()
                        .icon(icon("arrow-left"))
                        .accessibility_label("All broadcasts")
                        .on_click(cx.listener(|this, _, _, cx| this.leave_tour(cx))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.highlighted)
                        .child(tour.name.clone()),
                )
                .when(self.broadcasts.current().is_none(), |bar| {
                    let allowed = super::broadcast_engine::assistance(cx);
                    bar.child(
                        h_flex()
                            .gap(px(8.))
                            .text_size(px(13.))
                            .child(
                                Switch::new("broadcast-grid-evaluations")
                                    .large()
                                    .checked(
                                        crate::prefs::get(cx)
                                            .broadcast_grid_evaluations
                                            .unwrap_or(true),
                                    )
                                    .disabled(!self.broadcasts.engine_ready() || !allowed)
                                    .accessibility_label("Evaluation bars")
                                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                                        crate::prefs::set(
                                            cx,
                                            ViewPreference::BroadcastGridEvaluations(Some(*on)),
                                        );
                                        this.engine_changed(cx);
                                    })),
                            )
                            .child("Evaluation bars"),
                    )
                })
                .child(
                    div().w(px(190.)).child(
                        Select::new(&self.broadcasts.round_select)
                            .small()
                            .accessibility_label("Round")
                            .placeholder(if rounds > 0 {
                                "Choose a round"
                            } else {
                                "No rounds yet"
                            }),
                    ),
                )
                .child(self.round_alerts(tour, cx))
                .children(self.tour_menu(cx))
                .into_any_element(),
        )
    }

    pub(super) fn broadcasts_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        if self.broadcasts.tour.is_none() {
            return self.directory(window, cx, palette);
        }
        if self.broadcasts.current().is_some() {
            return self.broadcast_game(window, cx, palette);
        }
        let tab_bar = self.tour_tab_bar(cx, palette);
        if self.broadcasts.tabs.tab != TourTab::Boards {
            return v_flex()
                .gap(px(12.))
                .child(tab_bar)
                .child(self.tour_tab_body(cx, palette))
                .into_any_element();
        }
        let games = self.broadcasts.games.clone();
        let grid_evaluations = grid_evaluations(cx);
        // The boards of a row share the page's width, each at least `CELL_MIN`.
        let width = self.layout.width(window) - side_padding(window) * 2.;
        let (count, cell_width) = widgets::columns(width, CELL_MIN, GRID_GAP);
        let cells: Vec<AnyElement> = games
            .iter()
            .enumerate()
            .map(|(index, game)| {
                let board = self.broadcasts.preview(game, cx);
                let id = game.id.clone();
                let ongoing = game.ongoing;
                let result = game.result.clone();
                // The grid's estimates, while they are wanted and allowed.
                let estimate = grid_evaluations.then(|| self.broadcasts.grid_evaluation(game));
                let name = |side: Color| {
                    div().text_size(px(12.)).truncate().child(label(player_of(
                        &game.white,
                        &game.black,
                        side,
                    )))
                };
                v_flex()
                    .id(("broadcast-cell", index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(format!("{} – {}", label(&game.white), label(&game.black)))
                    .gap(px(4.))
                    .p(px(8.))
                    .w(cell_width)
                    .flex_none()
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .cursor_pointer()
                    .pressable_card(palette)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.broadcasts.select_game(id.clone(), cx);
                        this.engine_changed(cx);
                    }))
                    .child(name(Color::Black))
                    .child(
                        h_flex()
                            .w_full()
                            // Square boards: the cell's width inside its padding, less the bar.
                            .h(cell_width
                                - px(16.)
                                - if estimate.is_some() { px(16.) } else { px(0.) })
                            .gap(px(8.))
                            .when_some(estimate.clone(), |row, (line, _)| {
                                row.child(
                                    crate::engine_view::eval_bar(
                                        line.as_ref(),
                                        Color::White,
                                        (!ongoing).then_some(result.as_str()),
                                    )
                                    .w(px(8.)),
                                )
                            })
                            .child(div().flex_1().h_full().child(board)),
                    )
                    .child(name(Color::White))
                    .child(
                        h_flex()
                            .justify_between()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child(if ongoing {
                                "Live".to_string()
                            } else {
                                result.clone()
                            })
                            .when_some(
                                estimate.filter(|_| ongoing),
                                |status, (line, unavailable)| {
                                    let (text, tip) = match (&line, unavailable) {
                                        (_, true) => {
                                            ("—".to_string(), "Evaluation unavailable".to_string())
                                        }
                                        (Some(line), _) => (
                                            format_eval(Some(line)),
                                            format!("Stockfish · depth {}", line.depth),
                                        ),
                                        (None, _) => (
                                            format_eval(None),
                                            "Waiting for evaluation".to_string(),
                                        ),
                                    };
                                    status.child(
                                        div()
                                            .id(("broadcast-cell-eval", index))
                                            .tooltip(move |window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(
                                                    tip.clone(),
                                                )
                                                .build(window, cx)
                                            })
                                            .child(text),
                                    )
                                },
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap(px(12.))
            .child(tab_bar)
            .when(self.broadcasts.ended && games.is_empty(), |body| {
                body.child(widgets::hint("No games in this round yet", palette))
            })
            .children({
                let mut cells = cells.into_iter().peekable();
                let mut rows = Vec::new();
                while cells.peek().is_some() {
                    rows.push(h_flex().gap(GRID_GAP).children(cells.by_ref().take(count)));
                }
                rows
            })
            .into_any_element()
    }

    /// The tournaments: live now, coming up and recently finished, or the search's results.
    fn directory(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let broadcasts = &self.broadcasts;
        let searching = !broadcasts.query.read(cx).value().trim().is_empty();
        let sections: Vec<(Option<BroadcastSection>, &str, Vec<BroadcastSummary>)> = if searching {
            vec![(None, "Search results", broadcasts.results.clone())]
        } else if broadcasts.directory.filter == Filter::Mine {
            let mine = broadcasts.directory.mine();
            if mine.is_empty() {
                Vec::new()
            } else {
                vec![(Some(BroadcastSection::Past), "Your broadcasts", mine)]
            }
        } else {
            let list = match broadcasts.directory.filter {
                Filter::Official => broadcasts.directory.official().cloned(),
                _ => broadcasts.list.clone(),
            }
            .unwrap_or_default();
            [
                (BroadcastSection::Active, "Live now"),
                (BroadcastSection::Upcoming, "Coming up"),
                (BroadcastSection::Past, "Recently finished"),
            ]
            .into_iter()
            .map(|(key, title)| {
                (
                    Some(key),
                    title,
                    list.iter()
                        .filter(|item| item.section == key)
                        .cloned()
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, _, items)| !items.is_empty())
            .collect()
        };
        // The page's width inside its padding: the grids share it out.
        let width = self.layout.width(window) - side_padding(window) * 2.;
        let disabled = Self::playing_own_game(cx);
        let now = kchess_games::now_ms();
        let status = status_line(
            searching,
            broadcasts.searching.busy(),
            broadcasts.loading.busy(),
            broadcasts.results.is_empty(),
            broadcasts.searching.error().is_some(),
        );
        let mut index = 0usize;
        v_flex()
            .gap(px(20.))
            .child(
                h_flex()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Tournament broadcasts"),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .when(organise::account(cx).is_some(), |row| {
                                row.child(self.new_broadcast_button(cx))
                            })
                            .child(
                                div().w(px(300.)).child(
                                    Input::new(&broadcasts.query)
                                        .prefix(icon("search").size(px(14.)))
                                        .aria_label("Search broadcasts"),
                                ),
                            ),
                    ),
            )
            .when(!searching, |body| {
                body.child(self.filter_pills(cx, palette))
            })
            .when(
                !searching
                    && broadcasts.directory.filter != Filter::Top
                    && broadcasts.directory.busy(),
                |body| body.child(widgets::loading("Reading the broadcasts…", palette)),
            )
            .when_some(
                broadcasts
                    .directory
                    .error()
                    .filter(|_| !searching && broadcasts.directory.filter != Filter::Top)
                    .cloned(),
                |body, error| {
                    let filter = broadcasts.directory.filter;
                    body.child(widgets::retry_line(
                        "broadcasts-filter-retry",
                        error,
                        palette.error,
                        cx.listener(move |this, _, _, cx| this.choose_filter(filter, cx)),
                    ))
                },
            )
            .when(
                !searching && broadcasts.directory.filter == Filter::Mine,
                |body| body.children(self.mine_notice(cx, palette)),
            )
            .children(broadcasts.searching.error().cloned().map(|error| {
                div()
                    .text_size(px(13.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .children(status.map(|(status, loading)| {
                if loading {
                    widgets::loading(status, palette)
                } else {
                    widgets::hint(status, palette)
                }
            }))
            .when(
                broadcasts.directory.filter == Filter::Top
                    && shows_load_error(searching, broadcasts.loading.error().is_some()),
                |body| {
                    body.child(widgets::retry_line(
                        "broadcasts-retry",
                        broadcasts.loading.error().cloned().unwrap_or_default(),
                        palette.error,
                        cx.listener(|this, _, _, cx| this.broadcasts.load(cx)),
                    ))
                },
            )
            .children(self.broadcasts.alert_error.clone().map(|error| {
                div()
                    .text_size(px(13.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(
                !searching && !self.broadcasts.alerts(cx).is_empty(),
                |body| body.child(self.alert_list(width, cx, palette)),
            )
            .children(sections.into_iter().map(|(section, title, items)| {
                let list = if section == Some(BroadcastSection::Past) {
                    self.broadcast_rows(&items, width, &mut index, disabled, cx, palette)
                } else {
                    self.broadcast_cards(&items, width, &mut index, disabled, now, cx, palette)
                };
                v_flex()
                    .gap(px(12.))
                    .child(widgets::heading(title, palette))
                    .child(list)
            }))
            .children(if searching {
                self.creator_pager(false, cx)
            } else if self.broadcasts.directory.filter == Filter::Mine {
                self.creator_pager(true, cx)
            } else {
                None
            })
            .into_any_element()
    }

    /// Live and coming broadcasts, and a search's: cards with their covers, as many to a row as
    /// fit the page's width at `CARD_MIN` each, sharing it.
    #[allow(clippy::too_many_arguments)]
    fn broadcast_cards(
        &self,
        items: &[BroadcastSummary],
        width: Pixels,
        index: &mut usize,
        disabled: bool,
        now: f64,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, card_width) = widgets::columns(width, CARD_MIN, GRID_GAP);
        // Lichess's covers are twice as wide as they are tall.
        let cover_height = (card_width / 2.).floor();
        let mut cards = items
            .iter()
            .map(|item| {
                *index += 1;
                let tour = item.tour_id.clone();
                let live = item.ongoing;
                // A finished broadcast has no round left to be alerted to.
                let alertable = item.section != BroadcastSection::Past && !disabled;
                let cover = self.cover(item, cx);
                v_flex()
                    .id(("broadcast-card", *index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(item.tour_name.clone())
                    .w(card_width)
                    .flex_none()
                    .rounded(radii::BOX)
                    .overflow_hidden()
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .when(disabled, |card| card.opacity(0.6))
                    .when(!disabled, |card| {
                        card.cursor_pointer()
                            .pressable_card(palette)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_tour(tour.clone(), window, cx)
                            }))
                    })
                    .child(
                        // Inside the card's border; GPUI does not clip to the card's rounded
                        // corners.
                        div()
                            .h(cover_height)
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded_t(radii::BOX - px(1.))
                            .bg(palette.accented)
                            .map(|area| match cover {
                                Some(cover) => area.child(
                                    img(cover)
                                        .size_full()
                                        .rounded_t(radii::BOX - px(1.))
                                        .object_fit(ObjectFit::Cover),
                                ),
                                None => area.child(
                                    icon("radio").size(px(28.)).text_color(palette.text_muted),
                                ),
                            }),
                    )
                    .child(
                        v_flex()
                            .gap(px(4.))
                            .p(px(12.))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .gap(px(8.))
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .child(
                                        div()
                                            .truncate()
                                            .child(item.round_name.clone().unwrap_or_default()),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .when(live, |time| {
                                                time.text_color(palette.error)
                                                    .font_weight(FontWeight::MEDIUM)
                                            })
                                            .child(timing(item, now)),
                                    )
                                    .when(alertable, |row| {
                                        row.child(self.alert_bell(
                                            ElementId::NamedInteger(
                                                "broadcast-bell".into(),
                                                *index as u64,
                                            ),
                                            &item.tour_id,
                                            cx,
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .line_clamp(2)
                                    .child(item.tour_name.clone()),
                            )
                            .children(item.players.clone().map(|players| {
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .line_clamp(2)
                                    .child(players)
                            })),
                    )
                    .into_any_element()
            })
            .peekable();
        let mut rows = Vec::new();
        while cards.peek().is_some() {
            rows.push(
                h_flex()
                    .items_stretch()
                    .gap(GRID_GAP)
                    .children(cards.by_ref().take(count)),
            );
        }
        v_flex().gap(GRID_GAP).children(rows).into_any_element()
    }

    /// Finished broadcasts: a row each with a small cover, as many to a line as fit at
    /// `ROW_MIN`, so a long list takes little room.
    fn broadcast_rows(
        &self,
        items: &[BroadcastSummary],
        width: Pixels,
        index: &mut usize,
        disabled: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, row_width) = widgets::columns(width, ROW_MIN, ROW_GAP);
        let mut rows = items
            .iter()
            .map(|item| {
                *index += 1;
                let tour = item.tour_id.clone();
                let cover = self.cover(item, cx);
                h_flex()
                    .id(("broadcast-row", *index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(item.tour_name.clone())
                    .w(row_width)
                    .flex_none()
                    .gap(px(12.))
                    .p(px(8.))
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .when(disabled, |row| row.opacity(0.6))
                    .when(!disabled, |row| {
                        row.cursor_pointer()
                            .pressable_card(palette)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_tour(tour.clone(), window, cx)
                            }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(THUMB_WIDTH)
                            .h(THUMB_WIDTH / 2.)
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded(radii::SMALL)
                            .bg(palette.accented)
                            .map(|area| match cover {
                                Some(cover) => area.child(
                                    img(cover)
                                        .size_full()
                                        .rounded(radii::SMALL)
                                        .object_fit(ObjectFit::Cover),
                                ),
                                None => area.child(
                                    icon("radio").size(px(16.)).text_color(palette.text_muted),
                                ),
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(item.tour_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .truncate()
                                    .child(
                                        item.players
                                            .clone()
                                            .or_else(|| item.round_name.clone())
                                            .unwrap_or_default(),
                                    ),
                            ),
                    )
                    .into_any_element()
            })
            .peekable();
        let mut lines = Vec::new();
        while rows.peek().is_some() {
            lines.push(h_flex().gap(ROW_GAP).children(rows.by_ref().take(count)));
        }
        v_flex().gap(ROW_GAP).children(lines).into_any_element()
    }

    /// A broadcast's cover once it has arrived; the placeholder until then.
    fn cover(
        &self,
        item: &BroadcastSummary,
        cx: &mut Context<Self>,
    ) -> Option<std::sync::Arc<Image>> {
        let url = item.image.as_deref()?;
        crate::remote_image::handle(cx).update(cx, |images, cx| images.get(url, cx))
    }

    /// Back from the board open to the round's boards.
    pub(super) fn all_boards(&mut self, cx: &mut Context<Self>) {
        self.broadcasts.selected.clear();
        self.broadcasts.redo = None;
        self.broadcasts.return_to_game();
        self.engine_changed(cx);
    }

    /// The board open, on the analysis board at the move shown; once this page is no longer being
    /// updated, as leaving Watch tells it it is hidden.
    pub(super) fn analyse_broadcast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = self.broadcasts.current() else {
            return;
        };
        let pgn = game.pgn.clone();
        let origin = origin_of(&game.white, &game.black);
        let (ply, orientation) = (self.broadcasts.shown_ply(), self.broadcasts.orientation);
        window.defer(cx, move |window, cx| {
            analyse_board(pgn, ply, orientation, origin, window, cx)
        });
    }

    /// One board followed: players and clocks, the moves, All boards and Analyse.
    fn broadcast_game(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let broadcasts = &self.broadcasts;
        let Some(game) = broadcasts.current().cloned() else {
            return div().into_any_element();
        };
        let set = crate::settings::frontend(cx).piece_set.clone();
        let orientation = broadcasts.orientation;
        let moves = game.moves.clone();
        let ply = broadcasts.shown_ply();
        let setup = setup_of(&game);
        let fen = if ply < moves.len() {
            view::position_at(&setup, &moves, ply)
                .as_ref()
                .map(kchess_domain::rules::make_fen)
                .unwrap_or_default()
        } else {
            game.fen.clone()
        };
        let clocks = broadcasts.clocks.get(&game.id).copied();
        let line = |color: Color| {
            let player = player_of(&game.white, &game.black, color);
            let running = clocks.is_some_and(|clocks| clocks.ticking == Some(color));
            let clock = clocks
                .and_then(|clocks| clocks.remaining(color))
                .map(format_clock);
            widgets::player_line(
                h_flex()
                    .gap(px(8.))
                    .child(widgets::avatar(
                        icon("user"),
                        if color == Color::White {
                            Side::White
                        } else {
                            Side::Black
                        },
                        running,
                        palette,
                    ))
                    .child(label(player))
                    .children(widgets::material(
                        &fen,
                        color == Color::White,
                        &set,
                        palette,
                    )),
                None,
                clock.map(|text| widgets::clock(text.into(), running, palette).into_any_element()),
            )
        };
        // The bar's room is kept beside the board whether or not it shows.
        let bar_room = crate::engine_view::EVAL_BAR + px(8.);
        let board_size = self.layout.board_size_in(bar_room, super::HEADER, window);
        let eval_bar = self.broadcast_eval_bar(cx);
        let board_column = v_flex()
            .w(board_size + bar_room)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(div().pl(bar_room).child(line(!orientation)))
            .child(
                h_flex()
                    .h(board_size)
                    .gap(px(8.))
                    .map(|row| match eval_bar {
                        Some(bar) => row.child(bar),
                        None => row.pl(bar_room),
                    })
                    .child(
                        div()
                            .size(board_size)
                            .child(crate::board::cached(&broadcasts.board)),
                    ),
            )
            .child(div().pl(bar_room).child(line(orientation)));
        let board_column = crate::game::surface::wheel(board_column, cx);
        let sans = view::sans(&setup, &moves);
        let page = cx.entity().downgrade();
        let select = move |ply: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                let count = page.broadcasts.current().map_or(0, |game| game.moves.len());
                page.broadcasts.return_to_game();
                page.broadcasts.ply = (ply < count).then_some(ply);
                page.engine_changed(cx);
            })
            .ok();
        };
        let flip_page = cx.entity().downgrade();
        let flip: widgets::ClickHandler = Box::new(move |_, _, cx| {
            flip_page
                .update(cx, |page, cx| {
                    page.broadcasts.orientation = !page.broadcasts.orientation;
                    page.broadcasts.redraw(cx);
                    cx.notify();
                })
                .ok();
        });
        let ongoing = game.ongoing;
        let banner =
            h_flex()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(widgets::StatusBanner::new(
                    Tone::Plain,
                    if ongoing { icon("radio") } else { icon("flag") },
                    result_text(&game).into(),
                )));
        let pgn = game.pgn.clone();
        let origin = origin_of(&game.white, &game.black);
        let panel = widgets::side_panel(palette)
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(self.broadcast_engine_panel(cx, palette))
            .child(banner)
            .child(div().flex_1().min_h(px(120.)).child(widgets::moves_list(
                "broadcast-moves",
                widgets::MoveSheet {
                    sans: &sans,
                    shown: ply,
                    first: view::first_move(&setup),
                },
                "No moves yet".into(),
                select.clone(),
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
                h_flex()
                    .gap(px(8.))
                    .pt(px(14.))
                    .border_t_1()
                    .border_color(palette.border)
                    .child(
                        Button::new("broadcast-all")
                            .outline()
                            .icon(icon("layout-grid"))
                            .label("All boards")
                            .on_click(cx.listener(|this, _, _, cx| this.all_boards(cx))),
                    )
                    .child(
                        Button::new("broadcast-analyse")
                            .outline()
                            .icon(icon("microscope"))
                            .label("Analyse")
                            .on_click(move |_, window, cx| {
                                analyse_board(
                                    pgn.clone(),
                                    ply,
                                    orientation,
                                    origin.clone(),
                                    window,
                                    cx,
                                )
                            }),
                    ),
            );
        if self.layout.is_stacked() {
            return v_flex()
                .items_center()
                .gap(LAYOUT_GAP)
                .child(board_column)
                .child(div().w(board_size).max_w_full().child(panel))
                .into_any_element();
        }
        h_flex()
            .items_start()
            .justify_center()
            .gap(LAYOUT_GAP)
            .child(board_column)
            .child(panel)
            .into_any_element()
    }
}

/// A broadcast's board on the analysis board, at `ply`.
fn analyse_board(
    pgn: String,
    ply: usize,
    orientation: Color,
    origin: crate::game::played::GameOrigin,
    window: &mut Window,
    cx: &mut App,
) {
    kchess_ui_board::analysis::open(
        kchess_ui_board::analysis::Open::Pgn {
            pgn,
            opening: Opening {
                ply,
                orientation: Some(orientation),
                origin: Some(origin.clone()),
                review: false,
            },
            unreadable: false,
        },
        window,
        cx,
    );
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use shakmaty::Color;

    use super::{Clocks, result_text, shows_load_error, status_line, timing};
    use kchess_contracts::types::{BroadcastGame, BroadcastSection, BroadcastSummary, WatchPlayer};

    fn board(ongoing: bool, result: &str) -> BroadcastGame {
        let player = |name: &str| WatchPlayer {
            name: name.into(),
            title: None,
            rating: None,
        };
        BroadcastGame {
            id: "c".into(),
            name: "A - B".into(),
            white: player("A"),
            black: player("B"),
            result: result.into(),
            start_fen: String::new(),
            moves: Vec::new(),
            fen: String::new(),
            last_move: None,
            white_clock: None,
            black_clock: None,
            ongoing,
            pgn: String::new(),
        }
    }

    fn card(ongoing: bool, section: BroadcastSection, starts_at: Option<f64>) -> BroadcastSummary {
        BroadcastSummary {
            players: None,
            tour_id: "t".into(),
            tour_name: "T".into(),
            description: None,
            image: None,
            round_id: None,
            round_name: None,
            ongoing,
            starts_at: starts_at.map(|at| at as i64),
            section,
        }
    }

    /// The line under the search box says what is going on: searching or loading wait, an empty
    /// search that did not fail says so, and a failed or idle one says nothing.
    #[test]
    fn the_status_line_follows_what_runs() {
        // searching, search_busy, load_busy, no_results, search_failed
        assert_eq!(
            status_line(true, true, false, true, false),
            Some(("Searching…", true))
        );
        assert_eq!(
            status_line(false, false, true, true, false),
            Some(("Loading broadcasts…", true))
        );
        // A load under a search says nothing of loading, but the empty result waits on it.
        assert_eq!(
            status_line(true, false, true, true, false),
            Some(("No broadcasts found", true))
        );
        assert_eq!(
            status_line(true, false, false, true, false),
            Some(("No broadcasts found", false))
        );
        assert_eq!(status_line(true, false, false, true, true), None);
        assert_eq!(status_line(true, false, false, false, false), None);
        assert_eq!(status_line(false, false, false, true, false), None);
        assert_eq!(status_line(false, false, false, false, false), None);
        assert_eq!(
            status_line(false, true, false, true, false).map(|s| s.1),
            Some(true)
        );
    }

    /// The list's failure and its retry show on the directory only, not while a search is typed.
    #[test]
    fn the_lists_failure_shows_only_off_a_search() {
        assert!(shows_load_error(false, true));
        assert!(!shows_load_error(true, true));
        assert!(!shows_load_error(false, false));
        assert!(!shows_load_error(true, false));
    }

    #[test]
    fn cards_say_when_a_broadcast_is() {
        let now = 1_000_000_000_000.;
        let upcoming = |at: f64| card(false, BroadcastSection::Upcoming, Some(at));
        assert_eq!(
            timing(&card(true, BroadcastSection::Active, None), now),
            "Live"
        );
        assert_eq!(
            timing(&card(false, BroadcastSection::Past, None), now),
            "Finished"
        );
        assert_eq!(timing(&upcoming(now + 20. * 60_000.), now), "in 20 min");
        assert_eq!(timing(&upcoming(now + 150. * 60_000.), now), "in 3 hours");
        assert_eq!(timing(&upcoming(now - 1.), now), "Starting soon");
    }

    #[test]
    fn results_read_in_words() {
        assert_eq!(result_text(&board(true, "*")), "Live");
        assert_eq!(result_text(&board(false, "0-1")), "Black won · 0–1");
        assert_eq!(result_text(&board(false, "1/2-1/2")), "Draw · ½–½");
    }

    #[test]
    fn only_the_side_to_move_loses_time_and_a_pause_keeps_it() {
        let mut clocks = Clocks {
            white: Some(60.),
            black: Some(30.),
            ticking: Some(Color::Black),
            at: Instant::now() - Duration::from_secs(10),
        };
        assert_eq!(clocks.remaining(Color::White), Some(60_000.));
        let black = clocks.remaining(Color::Black).unwrap();
        assert!((19_000. ..=20_100.).contains(&black));
        clocks.pause();
        assert_eq!(clocks.ticking, None);
        assert!((19. ..=20.1).contains(&clocks.black.unwrap()));
    }
}
