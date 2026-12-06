//! Watch → Broadcasts: the tournaments Lichess
//! relays, searchable; a tournament's rounds and boards with their clocks; one board followed
//! move by move, and Analyse.

use crate::loading::Loading;
use futures::FutureExt as _;
use kchess_contracts::calls;
use kchess_contracts::check::LichessId;
use kchess_contracts::types::{
    BroadcastGame, BroadcastSection, BroadcastSummary, BroadcastTourDetail, BroadcastUpdate,
    GameResult,
};
use kchess_domain::variant::Setup;
use kchess_ui_app::live::Live;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shakmaty::Color;

use super::WatchPage;
use super::broadcast_engine::BroadcastEngine;
use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::view;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, Choice, KeyboardFocus as _};
use kchess_ui::icon;

mod alerts;
mod directory;
mod draw;
mod navigate;
mod organise;
mod tour;

use organise::Directory;
use tour::TourTabs;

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
/// Start reading the covers of `items` as they are listed, so the cards find them when drawn.
fn want_covers(items: &[BroadcastSummary], cx: &mut App) {
    let covers = crate::remote_image::handle(cx);
    covers.update(cx, |covers, cx| {
        for url in items.iter().filter_map(|item| item.image.as_deref()) {
            covers.want(url, cx);
        }
    });
}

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

/// A directory section: its kind, title and broadcasts.
type Section = (
    Option<BroadcastSection>,
    &'static str,
    Vec<BroadcastSummary>,
);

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
    match game.result {
        GameResult::WhiteWins => "White won · 1–0".into(),
        GameResult::BlackWins => "Black won · 0–1".into(),
        GameResult::Draw => "Draw · ½–½".into(),
        GameResult::Unknown => GameResult::Unknown.to_string(),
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
            |this, answer, cx| {
                if let Ok(list) = answer {
                    want_covers(&list, cx);
                    this.broadcasts.list = Some(list);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use shakmaty::Color;

    use super::{Clocks, GameResult, result_text, shows_load_error, status_line, timing};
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
            result: GameResult::from_key(result).unwrap(),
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
