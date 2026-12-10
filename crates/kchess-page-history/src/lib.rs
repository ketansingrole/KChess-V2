//! The History page: the games played against the
//! computer and over the board, filtered by result and searched by opponent or opening, twenty to a
//! page, each opened to go through
//! move by move, exported as PGN or deleted.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// The app's services, the design system and the board, under the names this page's modules use.
// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_domain::pgn::tag;
use kchess_domain::pgn::{HISTORY_COMPUTER_EVENT, HISTORY_OTB_EVENT};
use kchess_hack as _;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use kchess_ui::{dates, quick_pick, theme};
use kchess_ui_app::{accounts, core, loading, network, played, reviews, settings};
use kchess_ui_board::{export, game, widgets};

use crate::loading::Loading;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{HistoryKind, LichessGame, PlayedGame, Reply};
use kchess_domain::variant::Variant;
use kchess_ui::notice::Notice;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView;
use shakmaty::Color;

use crate::played::{PlayedGames, PlayedHandle};
use kchess_ui::icon;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};
use replay::GameReplay;

mod account_games;
mod lichess;
mod list;
mod replay;
use crate::theme::Palette;
use crate::widgets::Pressable as _;
use crate::widgets::{KeyboardFocus as _, Pill};
use kchess_ui_board::analysis::Opening;
use kchess_ui_board::game_rows::{
    BADGE_WIDTH, badge, move_count, opening_name, opening_names_shown, opponent,
};
use list::*;

const PAGE_SIZE: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Computer,
    Board,
    Lichess,
    /// The online account's games bookmarked on Lichess.
    Bookmarks,
    /// The games the online account imported to Lichess.
    Imported,
}

impl Source {
    const ALL: [Source; 5] = [
        Source::Computer,
        Source::Board,
        Source::Lichess,
        Source::Bookmarks,
        Source::Imported,
    ];

    fn label(self) -> &'static str {
        match self {
            Source::Computer => text::PAGE_COMPUTER_SHORT.as_str(),
            Source::Board => text::PAGE_LOCAL.as_str(),
            Source::Lichess => text::history::ONLINE.as_str(),
            Source::Bookmarks => text::history::BOOKMARKS.as_str(),
            Source::Imported => text::history::IMPORTED.as_str(),
        }
    }

    fn kept(cx: &App) -> Option<Source> {
        let name = kchess_ui_app::prefs::get(cx).history_source.clone()?;
        Source::ALL
            .into_iter()
            .find(|source| format!("{source:?}") == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Period {
    Any,
    Day,
    Week,
    Month,
    Year,
}

const PERIODS: [(Period, kchess_ui::text::Message); 5] = [
    (Period::Any, text::history::ANY_TIME),
    (Period::Day, text::history::TODAY),
    (Period::Week, text::history::PAST_WEEK),
    (Period::Month, text::history::PAST_MONTH),
    (Period::Year, text::history::PAST_YEAR),
];

impl Period {
    fn label(self) -> text::Message {
        PERIODS
            .iter()
            .find(|(p, _)| *p == self)
            .map_or(text::history::ANY_TIME, |(_, l)| *l)
    }

    fn since(self, now: f64) -> f64 {
        const DAY: f64 = 24. * 60. * 60. * 1000.;
        let days = match self {
            Period::Any => return f64::NEG_INFINITY,
            Period::Day => 1.,
            Period::Week => 7.,
            Period::Month => 30.,
            Period::Year => 365.,
        };
        now - days * DAY
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    All,
    Win,
    Loss,
    White,
    Black,
    Draw,
    Unfinished,
}

impl Filter {
    fn kept(source: Source, cx: &App) -> Option<Filter> {
        let name = kchess_ui_app::prefs::get(cx).history_filter.clone()?;
        filters(source)
            .into_iter()
            .map(|(filter, _)| filter)
            .find(|filter| format!("{filter:?}") == name)
    }

    /// Whether a game of `outcome` is listed under the filter.
    fn shows(self, outcome: &str) -> bool {
        self == Filter::All || filter_of(outcome) == Some(self)
    }

    /// How many of the games of `outcomes` are listed under the filter.
    fn count(self, outcomes: &[String]) -> usize {
        outcomes
            .iter()
            .filter(|outcome| self.shows(outcome))
            .count()
    }
}

/// The filters a source's list offers, with their labels: yours against the computer, by
/// colour over the board.
fn filters(source: Source) -> Vec<(Filter, &'static str)> {
    if source == Source::Computer {
        vec![
            (Filter::All, text::history::ALL.as_str()),
            (Filter::Win, text::history::WINS.as_str()),
            (Filter::Loss, text::history::LOSSES.as_str()),
            (Filter::Draw, text::history::DRAWS.as_str()),
            (Filter::Unfinished, text::history::UNFINISHED.as_str()),
        ]
    } else {
        vec![
            (Filter::All, text::history::ALL.as_str()),
            (Filter::White, text::history::WHITE_WON.as_str()),
            (Filter::Black, text::history::BLACK_WON.as_str()),
            (Filter::Draw, text::history::DRAWS.as_str()),
            (Filter::Unfinished, text::history::UNFINISHED.as_str()),
        ]
    }
}

/// The pages a list of `games` takes; one when it is empty.
fn page_count(games: usize) -> usize {
    games.div_ceil(PAGE_SIZE).max(1)
}

/// The place in `listed` of the game `step` rows from `open` (-1 the one above, newer; 1 below),
/// skipping clock sessions, which have no moves to go through.
fn neighbour_at(listed: &[&PlayedGame], open: &str, step: isize) -> Option<usize> {
    let at = listed.iter().position(|game| game.id == open)?;
    let mut index = at as isize;
    loop {
        index += step;
        let game = listed.get(usize::try_from(index).ok()?)?;
        if game.source != HistoryKind::Clock {
            return Some(index as usize);
        }
    }
}

/// The filter a game falls under; clock-only sessions show only under All.
fn filter_of(outcome: &str) -> Option<Filter> {
    Some(match outcome {
        "win" => Filter::Win,
        "loss" => Filter::Loss,
        "white" => Filter::White,
        "black" => Filter::Black,
        "draw" => Filter::Draw,
        "unfinished" | "ongoing" => Filter::Unfinished,
        _ => return None,
    })
}

fn played_game(id: &str, cx: &App) -> Option<PlayedGame> {
    cx.global::<PlayedHandle>()
        .0
        .read(cx)
        .games()
        .iter()
        .find(|game| game.id == id)
        .cloned()
}

/// "300+3" as "5+3", each side of a split clock; "-" (no clock) as "∞".
fn time_label(control: &str) -> String {
    if control == "-" {
        return "∞".into();
    }
    control
        .split(" / ")
        .map(|side| match side.split_once('+') {
            Some((seconds, increment)) => {
                match (seconds.parse::<f64>(), increment.parse::<f64>()) {
                    (Ok(seconds), Ok(increment)) => {
                        crate::widgets::time_control(seconds / 60., increment)
                    }
                    _ => side.to_string(),
                }
            }
            None => side.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

/// The line under the opponent: why the game ended, or the clock's summary.
fn details(game: &PlayedGame) -> String {
    if game.source == HistoryKind::Clock {
        return game
            .clock_summary
            .clone()
            .unwrap_or_else(|| game.reason.clone());
    }
    if !game.result.is_decided() && !game.finished {
        String::new()
    } else {
        game.reason.as_str().to_string()
    }
}

/// The game as PGN, with the headers the app writes.
fn pgn(game: &PlayedGame) -> Option<String> {
    let clocks: Vec<&str> = game.time_control.as_str().split(" / ").collect();
    let split = clocks.len() > 1 && clocks[0] != clocks[1];
    let date = date_header(game.started_at);
    let mut headers = vec![
        (
            tag::EVENT,
            if game.source == HistoryKind::Computer {
                HISTORY_COMPUTER_EVENT
            } else {
                HISTORY_OTB_EVENT
            },
        ),
        (tag::WHITE, game.white.as_str()),
        (tag::BLACK, game.black.as_str()),
        (tag::RESULT, game.result.as_str()),
        (tag::DATE, date.as_str()),
        (tag::TIME_CONTROL, if split { "-" } else { clocks[0] }),
        (
            tag::TERMINATION,
            if !game.result.is_decided() {
                "unterminated"
            } else {
                game.reason.as_str()
            },
        ),
    ];
    if split {
        headers.push((tag::WHITE_TIME_CONTROL, clocks[0]));
        headers.push((tag::BLACK_TIME_CONTROL, clocks[1]));
    }
    crate::game::setup_pgn(&game.setup, &game.moves, &headers)
}

/// PGN's `Date`: the UTC day the game started, "2026.10.22".
fn date_header(millis: f64) -> String {
    crate::dates::utc_pgn_date(millis).unwrap_or_else(|| "????.??.??".into())
}

/// The game the last swipe back closed, to open again going forward while nothing changed since.
enum Redo {
    Played(Box<PlayedGame>),
    Lichess(Box<LichessGame>),
}

/// The page's actions, as its buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    AllGames,
    Export,
    Analyse,
    Review,
    Sync,
    ClearFilters,
}

/// Open the saved game on the analysis board.
fn analyse(game: &PlayedGame, window: &mut Window, cx: &mut App) {
    let Some(pgn) = pgn(game) else { return };
    kchess_ui_board::analysis::open(
        kchess_ui_board::analysis::Open::Pgn {
            pgn,
            opening: Opening::default(),
            unreadable: false,
        },
        window,
        cx,
    );
}

pub struct HistoryPage {
    source: Source,
    filter: Filter,
    period: Period,
    oldest_first: bool,
    /// The page of the list shown, from 0.
    page: usize,
    /// The game being gone through, and its board.
    open: Option<(PlayedGame, Entity<GameReplay>)>,
    message: Option<SharedString>,
    redo: Option<Redo>,
    /// Part of an opponent's or an opening's name the computer and board games are searched
    /// for; blank is none.
    search: String,
    search_input: Entity<InputState>,
    /// Each game's opening, by its id and length, worked out once.
    openings: std::cell::RefCell<std::collections::HashMap<(String, usize), Option<String>>>,
    /// Each played game's outcome by id, as of a revision of the played games: the list, its
    /// filters' counts and the pages ask for every game's outcome on every frame.
    outcomes: std::cell::RefCell<(u64, std::collections::HashMap<String, String>)>,
    /// The Lichess tab: synced games, their filters and the game open.
    lichess: lichess::LichessTab,
    /// The Bookmarks tab: the games, once read, or why they are not.
    bookmarks: account_games::AccountGames<LichessGame>,
    /// The games whose bookmark is being set or removed.
    bookmarking: std::collections::HashSet<String>,
    /// The Imported tab.
    imported: account_games::AccountGames<kchess_contracts::types::UploadedGame>,
    area: Measured,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for HistoryPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl HistoryPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> HistoryPage {
        let played = cx.global::<PlayedHandle>().0.clone();
        let (lichess, mut subscriptions) = lichess::new_tab(window, cx);
        let search_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(text::history::OPPONENT_OR_OPENING));
        subscriptions.push(
            cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let search = input.read(cx).value().trim().to_string();
                    if search != this.search {
                        this.search = search;
                        this.page = 0;
                        cx.notify();
                    }
                }
            }),
        );
        // Rows name their openings only while opening names are shown.
        let settings = cx.global::<crate::settings::SettingsHandle>().0.clone();
        subscriptions.push(cx.observe(&settings, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&played, |this, _, cx| {
            // A deleted game closes; the pages left shrink with the list.
            if let Some((game, _)) = &this.open
                && !this.all_games(cx).iter().any(|entry| entry.id == game.id)
            {
                this.open = None;
            }
            cx.notify();
        }));
        // The account filter offers the accounts there are; bookmarks and imported games belong
        // to a connected account, and signing out leaves the synced games.
        subscriptions.push(cx.observe_in(
            &crate::accounts::handle(cx),
            window,
            |this, accounts, window, cx| {
                this.sync_account_choices(window, cx);
                if matches!(this.source, Source::Bookmarks | Source::Imported)
                    && accounts.read(cx).connected().is_empty()
                {
                    this.choose_source(Source::Lichess, cx);
                }
                cx.notify();
            },
        ));
        let mut page = HistoryPage {
            source: Source::Computer,
            filter: Filter::All,
            period: Period::Any,
            oldest_first: false,
            page: 0,
            open: None,
            message: None,
            redo: None,
            search: String::new(),
            search_input,
            openings: Default::default(),
            outcomes: Default::default(),
            lichess,
            bookmarks: Default::default(),
            bookmarking: Default::default(),
            imported: Default::default(),
            area: Measured::default(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.sync_account_choices(window, cx);
        let connected = !crate::accounts::handle(cx).read(cx).connected().is_empty();
        if let Some(source) = Source::kept(cx).filter(|source| {
            *source != Source::Computer
                && (connected || !matches!(source, Source::Bookmarks | Source::Imported))
        }) {
            page.choose_source(source, cx);
        }
        if let Some(filter) = Filter::kept(page.source, cx) {
            page.filter = filter;
        }
        page
    }

    /// A game's opening, as `C40 King's Knight Opening`, in standard chess; worked out once.
    /// A played game's outcome (`outcome`), kept until the played games change.
    fn outcome_of(&self, game: &PlayedGame, cx: &App) -> String {
        let revision = cx.global::<PlayedHandle>().0.read(cx).revision();
        let mut kept = self.outcomes.borrow_mut();
        if kept.0 != revision {
            *kept = (revision, std::collections::HashMap::new());
        }
        kept.1
            .entry(game.id.as_str().to_string())
            .or_insert_with(|| game.outcome().to_string())
            .clone()
    }

    fn opening(&self, game: &PlayedGame) -> Option<String> {
        let moves = game.moves.len();
        let key = (game.id.as_str().to_string(), moves);
        self.openings
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| opening_name(game))
            .clone()
    }

    /// Whether a game's opponent (or players) or opening has the searched text in it.
    fn found(&self, game: &PlayedGame) -> bool {
        if self.search.is_empty() {
            return true;
        }
        let wanted = self.search.to_lowercase();
        [
            Some(game.white.clone()),
            Some(game.black.clone()),
            self.opening(game),
        ]
        .into_iter()
        .flatten()
        .any(|name| name.to_lowercase().contains(&wanted))
    }

    /// The games of the source shown, newest first, that the search finds.
    fn games<'a>(&self, cx: &'a App) -> Vec<&'a PlayedGame> {
        let since = self.period.since(dates::now_millis() as f64);
        let mut games: Vec<&PlayedGame> = self
            .all_games(cx)
            .into_iter()
            .filter(|game| game.started_at >= since && self.found(game))
            .collect();
        if self.oldest_first {
            games.reverse();
        }
        games
    }

    /// Every game of the source shown, newest first: the played games themselves, not copies
    /// (copying 500 games of history was half of drawing the page).
    fn all_games<'a>(&self, cx: &'a App) -> Vec<&'a PlayedGame> {
        let mut games: Vec<&PlayedGame> = cx
            .global::<PlayedHandle>()
            .0
            .read(cx)
            .games()
            .iter()
            .filter(|game| {
                (game.source == HistoryKind::Computer) == (self.source == Source::Computer)
            })
            .collect();
        games.sort_by(|a, b| b.started_at.total_cmp(&a.started_at));
        games
    }

    /// The games the list shows under its filter, newest first.
    fn listed<'a>(&self, cx: &'a App) -> Vec<&'a PlayedGame> {
        self.games(cx)
            .into_iter()
            .filter(|game| self.filter.shows(&self.outcome_of(game, cx)))
            .collect()
    }

    /// The game `step` rows from the open one in the list (-1 the one above, newer; 1 below),
    /// skipping clock sessions, which have no moves to go through.
    fn neighbour(&self, step: isize, cx: &App) -> Option<(usize, PlayedGame)> {
        let (open, _) = self.open.as_ref()?;
        let listed = self.listed(cx);
        let index = neighbour_at(&listed, &open.id, step)?;
        Some((index, (*listed.get(index)?).clone()))
    }

    /// Open the game `step` rows away, the list's page following it.
    fn step_game(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((index, game)) = self.neighbour(step, cx) {
            self.page = index / PAGE_SIZE;
            self.open_game(game, window, cx);
        }
    }

    /// Show the Lichess tab's list of one account's games (Following's Games).
    pub(crate) fn show_lichess_account(
        &mut self,
        account: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_source(Source::Lichess, cx);
        self.set_lichess_account(account, window, cx);
    }

    /// Open the first game on the Lichess list's page, as its row does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_first_lichess(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(game) = self.lichess.games.first().cloned() {
            self.open_lichess(game, window, cx);
        }
    }

    /// The first game on the Lichess list's page.
    #[cfg(any(test, feature = "test-support"))]
    pub fn first_lichess(&self) -> Option<LichessGame> {
        self.lichess.games.first().cloned()
    }

    /// The Lichess game open, and the ids its list's page shows.
    #[cfg(any(test, feature = "test-support"))]
    pub fn lichess_open(&self) -> (Option<String>, Vec<String>) {
        let id = |game: &LichessGame| game.id.clone();
        (
            self.lichess.open.as_ref().map(|(game, _)| id(game)),
            self.lichess.games.iter().map(id).collect(),
        )
    }

    /// The Lichess tab once loaded: its total and the openings of the games listed.
    #[cfg(any(test, feature = "test-support"))]
    pub fn lichess_listed(&self) -> Option<(usize, Vec<String>)> {
        let tab = &self.lichess;
        (!tab.loading.busy()).then(|| {
            let openings = tab
                .games
                .iter()
                .map(|game| game.opening.clone().unwrap_or_default())
                .collect();
            (tab.total, openings)
        })
    }

    /// The Lichess tab searched for `text`, as typed in its field (the screenshots).
    #[cfg(any(test, feature = "test-support"))]
    pub fn search_lichess(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_source(Source::Lichess, cx);
        self.lichess.search_input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
        self.lichess.search = text.to_string();
        self.lichess.page = 0;
        self.load_lichess(cx);
    }

    /// Show the Lichess tab's list (Home's Show all).
    pub(crate) fn show_lichess(&mut self, cx: &mut Context<Self>) {
        self.choose_source(Source::Lichess, cx);
    }

    /// Open a synced Lichess game on the Lichess tab (Home's recent games).
    pub(crate) fn show_lichess_game(
        &mut self,
        game: LichessGame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_source(Source::Lichess, cx);
        self.open_lichess(game, window, cx);
    }

    fn choose_source(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        self.filter = Filter::All;
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::HistorySource(Some(format!("{source:?}"))),
        );
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::HistoryFilter(None),
        );
        self.page = 0;
        self.open = None;
        self.redo = None;
        if source == Source::Lichess {
            self.lichess.opening.invalidate();
            self.lichess.open = None;
            self.load_lichess(cx);
        }
        if source == Source::Bookmarks {
            self.load_bookmarks(cx);
        }
        if source == Source::Imported {
            self.load_imported(cx);
        }
        cx.notify();
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.clear();
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn choose_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::HistoryFilter(Some(format!("{filter:?}"))),
        );
        self.page = 0;
        cx.notify();
    }

    fn choose_period(&mut self, period: Period, cx: &mut Context<Self>) {
        self.period = period;
        self.page = 0;
        cx.notify();
    }

    fn turn_order(&mut self, cx: &mut Context<Self>) {
        self.oldest_first = !self.oldest_first;
        self.page = 0;
        cx.notify();
    }

    fn open_game(&mut self, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        let replay = cx.new(|cx| {
            GameReplay::new(
                game.setup.clone(),
                game.moves.clone(),
                Color::White,
                game.white.clone(),
                game.black.clone(),
                cx,
            )
        });
        window.focus(&replay.read(cx).focus_handle(cx), cx);
        self.open = Some((game, replay));
        self.message = None;
        self.redo = None;
        cx.notify();
    }

    /// Open a game by its id, on the tab it belongs to (Home's recent games). A clock session has
    /// nothing to go through.
    pub(crate) fn show_game(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let game = cx
            .global::<PlayedHandle>()
            .0
            .read(cx)
            .games()
            .iter()
            .find(|game| game.id == id)
            .cloned();
        let Some(game) = game else { return };
        self.source = if game.source == HistoryKind::Computer {
            Source::Computer
        } else {
            Source::Board
        };
        self.filter = Filter::All;
        self.page = 0;
        if game.source != HistoryKind::Clock {
            self.open_game(game, window, cx);
        }
        cx.notify();
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::AllGames if self.open.is_some() => self.close_game(window, cx),
            Action::AllGames => self.close_lichess(window, cx),
            Action::Export => {
                if let Some((game, _)) = self.open.clone() {
                    self.export(&game, window, cx);
                }
            }
            Action::Analyse => {
                if let Some((game, _)) = &self.open {
                    analyse(game, window, cx);
                }
            }
            Action::Review => {
                if let Some((game, replay)) = self.lichess.open.clone() {
                    let ply = replay.read(cx).ply();
                    lichess::open_review(game, ply, window, cx);
                }
            }
            Action::Sync => self.sync_lichess(window, cx),
            Action::ClearFilters => self.clear_lichess_filters(window, cx),
        }
    }

    fn close_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.redo = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Save the game as PGN where the player picks, or copy a clock session's summary.
    fn export(&mut self, game: &PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        if game.source == HistoryKind::Clock {
            let summary = text::history::time_control(
                game.white.as_str(),
                game.black.as_str(),
                game.reason.as_str(),
                game.clock_summary.as_deref().unwrap_or_default(),
                game.time_control.as_str(),
            );
            cx.write_to_clipboard(ClipboardItem::new_string(summary));
            window.push_notice(text::history::CLOCK_SUMMARY_COPIED, cx);
            return;
        }
        let Some(pgn) = pgn(game) else {
            self.message = Some(text::history::EXPORT_FAILED.into());
            cx.notify();
            return;
        };
        let name = format!("kchess-{}.pgn", game.id.as_str());
        let saved = crate::export::save_text(&name, pgn, cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            this.update_in(cx, |this, window, cx| {
                this.saved(text::history::SAVED_THE_PGN.into(), saved, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Save the games listed (filter and search applied) as one PGN file where the player picks.
    /// Clock sessions have no moves to save and are left out.
    fn export_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let games: Vec<PlayedGame> = self
            .listed(cx)
            .into_iter()
            .filter(|game| game.source != HistoryKind::Clock)
            .cloned()
            .collect();
        if games.is_empty() {
            return;
        }
        let name = format!(
            "kchess-{}-games-{}.pgn",
            if self.source == Source::Computer {
                "computer"
            } else {
                "board"
            },
            crate::dates::today_iso()
        );
        let composing = cx.background_spawn(async move {
            let pgns: Vec<String> = games.iter().filter_map(pgn).collect();
            (pgns.len(), pgns.join("\n\n"))
        });
        let chosen = crate::export::choose_new_path(&name, cx);
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let (saved, count) = match chosen.await {
                Some(Ok(path)) => {
                    let (count, text) = composing.await;
                    let written =
                        crate::export::write_file(&executor, path, text.into_bytes()).await;
                    (Some(written), count)
                }
                other => (other, 0),
            };
            let title = text::history::saved(text::games_count(text::Count::of(count as f64)));
            this.update_in(cx, |this, window, cx| {
                this.saved(title.into(), saved, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn saved(
        &mut self,
        title: SharedString,
        saved: Option<Result<std::path::PathBuf, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match saved {
            Some(Ok(path)) => window.push_notice(crate::export::saved_notice(title, path), cx),
            Some(Err(cause)) => {
                self.message = Some(text::history::export_failed_2(&cause).into());
                cx.notify();
            }
            None => {}
        }
    }

    /// Delete a game at once; its notice's Undo puts it back where it was.
    fn delete(&mut self, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        let played = cx.global::<PlayedHandle>().0.clone();
        let id = game.id.clone();
        let Some((index, removed)) =
            played.update(cx, |played: &mut PlayedGames, cx| played.remove(&id, cx))
        else {
            return;
        };
        window.push_notice(
            widgets::action_notification(
                Notice::new().title(text::history::GAME_DELETED),
                "undo-delete-game",
                text::history::UNDO.as_str(),
                move |_, cx| {
                    let (played, removed) = (played.clone(), removed.clone());
                    played.update(cx, |played: &mut PlayedGames, cx| {
                        played.restore(index, removed, cx)
                    });
                },
            ),
            cx,
        );
    }

    fn ask_delete_listed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .listed(cx)
            .into_iter()
            .filter(|game| game.finished)
            .map(|game| game.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let page = cx.entity().downgrade();
        let count = text::games_count(text::Count::of(ids.len() as f64));
        widgets::confirm_danger(
            window,
            cx,
            text::history::delete(&count),
            text::history::EVERY_FINISHED_GAME_LISTED_IS_REMOVED,
            text::history::DELETE_2,
            move |window, cx| {
                let ids = ids.clone();
                page.update(cx, |page, cx| page.delete_all(&ids, window, cx))
                    .ok();
            },
        );
    }

    fn delete_all(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let played = cx.global::<PlayedHandle>().0.clone();
        let removed: Vec<(usize, PlayedGame)> =
            played.update(cx, |played: &mut PlayedGames, cx| {
                ids.iter().filter_map(|id| played.remove(id, cx)).collect()
            });
        if removed.is_empty() {
            return;
        }
        let title =
            text::history::deleted(text::games_count(text::Count::of(removed.len() as f64)));
        window.push_notice(
            widgets::action_notification(
                Notice::new().title(title),
                "undo-delete-games",
                text::history::UNDO.as_str(),
                move |_, cx| {
                    let removed = removed.clone();
                    played.update(cx, |played: &mut PlayedGames, cx| {
                        for (index, game) in removed.into_iter().rev() {
                            played.restore(index, game, cx);
                        }
                    });
                },
            ),
            cx,
        );
    }

    pub(crate) fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if direction < 0 {
            if let Some((game, _)) = self.open.clone() {
                self.close_game(window, cx);
                self.redo = Some(Redo::Played(Box::new(game)));
            } else if let Some((game, _)) = self.lichess.open.clone() {
                self.close_lichess(window, cx);
                self.redo = Some(Redo::Lichess(Box::new(game)));
            }
            return;
        }
        match self.redo.take() {
            Some(Redo::Played(game)) => self.open_game(*game, window, cx),
            Some(Redo::Lichess(game)) => self.open_lichess(*game, window, cx),
            None => {}
        }
    }

    fn narrow(&self) -> bool {
        let width = self.area.size().width;
        width > px(0.) && kchess_ui_nav::size_class::SizeClass::of(width).is_compact()
    }
}

impl Render for HistoryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let error = cx.global::<PlayedHandle>().0.read(cx).error.clone();
        let header = v_flex()
            .px(side_padding(window))
            .pt(PAGE_TOP)
            .child(source_tabs(self.source, cx, &palette));
        // An open game has no text field: Escape anywhere in it goes back to the list.
        if let Some((game, replay)) = self.open.clone() {
            return div()
                .size_full()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if widgets::is_escape(event) {
                        this.close_game(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(self.render_open(&game, &replay, window, cx, &palette))
                .into_any_element();
        }
        if self.source == Source::Lichess
            && let Some((game, replay)) = self.lichess.open.clone()
        {
            return div()
                .size_full()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if widgets::is_escape(event) {
                        this.close_lichess(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(self.render_lichess_open(&game, &replay, window, cx, &palette))
                .into_any_element();
        }
        let body = match self.source {
            Source::Lichess => self.render_lichess(window, cx, &palette),
            Source::Bookmarks => self.render_bookmarks(cx, &palette),
            Source::Imported => self.render_imported(cx, &palette),
            _ => self.render_list(cx, &palette),
        };
        div()
            .id("history-page")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_y_scroll()
            .child(self.area.probe(cx))
            .child(header)
            .child(
                v_flex()
                    .gap(space::L)
                    .pt(space::XL)
                    .pb(PAGE_BOTTOM)
                    .px(side_padding(window))
                    .children(
                        self.message
                            .clone()
                            .map(|message| widgets::caption(message, &palette)),
                    )
                    .children(error.map(|error| {
                        div()
                            .text_size(font::LARGE)
                            .text_color(palette.error)
                            .child(SharedString::from(error))
                    }))
                    .child(body),
            )
            .into_any_element()
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        match self {
            Action::AllGames => ActionInfo::new(
                "history:all",
                text::history::ALL_GAMES,
                "arrow-left",
                "back list",
            ),
            Action::Export => ActionInfo::new(
                "history:export",
                text::history::EXPORT_PGN,
                "download",
                "save file",
            ),
            Action::Analyse => ActionInfo::new(
                "history:analyse",
                text::history::OPEN_ANALYSIS,
                "chart-line",
                "analysis board",
            ),
            Action::Review => ActionInfo::new(
                "history:review",
                text::NAV_REVIEW,
                "chart-line",
                "analysis accuracy",
            ),
            Action::Sync => ActionInfo::new(
                "history:sync",
                text::SYNC_GAMES,
                "refresh-cw",
                "lichess download",
            ),
            Action::ClearFilters => ActionInfo::new(
                "history:clear",
                text::history::CLEAR_FILTERS,
                "x",
                "reset all",
            ),
        }
    }
}

impl PageView for HistoryPage {
    const PAGE: Page = Page::History;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        HistoryPage::new(window, cx)
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        Some(self.source.label().into())
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::PlayedGame(id) => self.show_game(&id, window, cx),
            Link::LichessGames => self.show_lichess(cx),
            Link::LichessAccount(account) => self.show_lichess_account(account, window, cx),
            Link::LichessGame(game) => self.show_lichess_game(*game, window, cx),
            _ => {}
        }
    }

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, cx: &App) -> bool {
        if direction < 0 {
            return self.open.is_some() || self.lichess.open.is_some();
        }
        match &self.redo {
            Some(Redo::Played(game)) => {
                self.open.is_none() && self.games(cx).iter().any(|entry| entry.id == game.id)
            }
            Some(Redo::Lichess(game)) => {
                self.source == Source::Lichess
                    && self.lichess.open.is_none()
                    && self.lichess.games.iter().any(|entry| entry.id == game.id)
            }
            None => false,
        }
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        HistoryPage::step(self, direction, window, cx);
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.search_input.clone(), self.lichess.search_input.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        if self.open.is_some() {
            return vec![Action::AllGames, Action::Export, Action::Analyse];
        }
        if self.source != Source::Lichess {
            return Vec::new();
        }
        if let Some((game, _)) = &self.lichess.open {
            let mut actions = vec![Action::AllGames];
            if crate::game::pgn_analysable(game.pgn.as_deref().unwrap_or_default()) {
                actions.push(Action::Review);
            }
            return actions;
        }
        let accounts = crate::accounts::handle(cx).read(cx);
        let mut actions = Vec::new();
        // As Sync games shows on the tab: Chess.com players' games sync too.
        let syncable = !accounts.all().is_empty() || !accounts.chesscom().is_empty();
        if syncable && !accounts.busy {
            actions.push(Action::Sync);
        }
        if accounts.game_count() > 0 && self.lichess_filtered() {
            actions.push(Action::ClearFilters);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }

    fn places(_: &App) -> Vec<kchess_ui_nav::page::PageCommand> {
        vec![kchess_ui_nav::page::PageCommand {
            info: kchess_ui_nav::page::ActionInfo::new(
                "history:lichess",
                text::history::LICHESS_GAMES,
                "history",
                "synced online played",
            ),
            detail: Some(Self::PAGE.info().label.into()),
            run: std::rc::Rc::new(open_lichess),
        }]
    }
}

/// Game history's Lichess tab.
pub(crate) fn open_lichess(window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(Link::LichessGames, window, cx);
}

#[cfg(test)]
mod tests;
