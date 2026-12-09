//! Tournaments: Lichess's arena schedule as a
//! timeline with the account's teams' Swiss events, one tournament's details (join, standings or
//! a finished arena's results, a team battle's teams, the top game, games in progress and
//! totals, its games into a database, a Swiss event's TRF), and organising: creating and editing
//! arenas and Swiss events, a team battle's teams, a Swiss round's start, and ending an event.
//! Your game opens Play on Lichess and the top game Watch, each through the shell
//! (`kchess_ui_nav::link`), never naming the page.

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

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;
use kchess_ui::space;

use kchess_contracts::calls::{self, CoreCall};
use kchess_contracts::check::{
    Bounded, OptionalAccount, TeamId, TournamentId, TournamentPassword, Username,
};
use kchess_contracts::types::{
    Reply, TeamStanding, TournamentDetail, TournamentList, TournamentStanding, TournamentStatus,
    TournamentSummary, TournamentSystem,
};
use kchess_ui_app::live::Live;
use kchess_ui_app::loading::Epoch;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::PageView;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use kchess_ui::icon;
use kchess_ui::theme::Palette;
use kchess_ui_app::core::AppCore;
use kchess_ui_board::game::surface::TakesKeys as _;
use kchess_ui_board::widgets::{self, Pill};
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};

mod create;
mod event;
mod form;
mod organise;
mod pairings;
mod swiss;
mod timeline;

use kchess_ui_data::event_rows::control;

/// A finished arena's results are shown this many players a page.
const RESULTS_PAGE: usize = 25;
/// Lichess sends at most this many results at once (`ResultCount`).
const MAX_RESULTS: usize = 1000;

/// Standings and games move quickly while a tournament runs.
const REFRESH_EVERY: Duration = Duration::from_secs(15);
/// An event that has not started only needs to notice that it has.
const WAITING_REFRESH_EVERY: Duration = Duration::from_secs(60);
/// How often the top game's running clock is redrawn between refreshes.
const CLOCK_TICK: Duration = Duration::from_millis(250);

/// Whether an event of `status`, last read `since` ago, is due a refresh. `since` counts from
/// the answer, which comes a little after the tick that asked: the slack keeps a running event on
/// every tick rather than every other one.
fn refresh_due(status: TournamentStatus, since: Duration) -> bool {
    const SLACK: Duration = Duration::from_secs(2);
    match status {
        TournamentStatus::Started => since + SLACK >= REFRESH_EVERY,
        TournamentStatus::Created => since + SLACK >= WAITING_REFRESH_EVERY,
        TournamentStatus::Finished => false,
    }
}

/// Playable here, and open to the account (or nothing says it is not).
fn open_to_join(detail: &TournamentDetail) -> bool {
    detail.summary.playable
        && detail
            .verdicts
            .as_ref()
            .is_none_or(|verdicts| verdicts.accepted)
        && !needs_battle_team(detail)
}

/// A team battle the account never joined and is in none of its teams: Lichess lets only the
/// battle's teams play.
fn needs_battle_team(detail: &TournamentDetail) -> bool {
    detail
        .team_battle
        .as_ref()
        .is_some_and(|battle| battle.join_with.is_empty() && detail.me.is_none())
}

/// The team a team battle is joined with: the chosen one of the account's battle teams.
/// Lichess keeps the team of an account that joined before.
fn battle_team(detail: &TournamentDetail, chosen: usize) -> Option<String> {
    let teams = &detail.team_battle.as_ref()?.join_with;
    teams.get(chosen).or(teams.first()).cloned()
}

fn system_about(system: TournamentSystem) -> &'static str {
    match system {
        TournamentSystem::Arena => {
            "Arena: play as many games as you can before the clock runs out. You are paired again \
             as soon as a game ends. A win scores 2, a draw 1, and two wins in a row start a \
             streak that doubles them."
        }
        TournamentSystem::Swiss => {
            "Swiss: a set number of rounds. Each round everyone plays one game, against someone \
             on a similar score. A win scores 1, a draw half a point."
        }
    }
}

/// The pairing system Lichess names `name` ("arena", "swiss").
fn system_named(name: &str) -> TournamentSystem {
    if name == TournamentSystem::Swiss.as_str() {
        TournamentSystem::Swiss
    } else {
        TournamentSystem::Arena
    }
}

/// The tournament open, and what is known of it.
struct Open {
    system: String,
    id: String,
    detail: Option<TournamentDetail>,
    /// When `detail` arrived: the top game's clocks are as they were then.
    received: Instant,
    error: Option<SharedString>,
    page: usize,
    epoch: Epoch,
    /// A finished arena's results, from the best down to the page shown.
    results: Option<Vec<TournamentStanding>>,
    results_error: Option<SharedString>,
    results_reads: Epoch,
    /// A team battle's teams, best first.
    teams: Option<Vec<TeamStanding>>,
    teams_reads: Epoch,
    /// Which of the account's battle teams (`TeamBattle::join_with`) a join plays for.
    battle_team: usize,
}

impl Open {
    fn new(system: &str, id: &str) -> Open {
        Open {
            system: system.to_string(),
            id: id.to_string(),
            detail: None,
            received: Instant::now(),
            error: None,
            page: 1,
            epoch: Epoch::default(),
            results: None,
            results_error: None,
            results_reads: Epoch::default(),
            teams: None,
            teams_reads: Epoch::default(),
            battle_team: 0,
        }
    }

    /// A finished arena: its results take the standings' place.
    fn shows_results(&self) -> bool {
        self.system == "arena"
            && self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.summary.status == TournamentStatus::Finished)
    }
}

/// The page's actions, as its buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Refresh,
    Create,
    Back,
    Join,
    Game,
    Pause,
    Withdraw,
    CreateSwiss,
    Download,
    SaveTrf,
    Edit,
    TeamBattle,
    NextRound,
    End,
    /// Bulk pairings between the connected accounts: two at least.
    Pairings,
}

pub struct TournamentsPage {
    /// Only what KChess can play, or everything.
    playable_only: bool,
    list: Option<TournamentList>,
    /// The list's request: an answer to an earlier one (another account's) is dropped.
    loading: kchess_ui_app::loading::Loading,
    /// `JoinedTournament`s the core keeps, read again whenever another window or the core changes
    /// them; only the latest read is shown (a read asked before a join once came after the one
    /// the join started, and Join stayed).
    joined: Entity<Live<calls::JoinedTournaments>>,
    open: Option<Open>,
    password: Entity<InputState>,
    /// A join, leave or cancel while Lichess answers, and whether it asked the account to
    /// connect again (`needs_reconnect`); a failure is said in a notification.
    acting: kchess_ui_app::loading::Loading,
    /// The open Swiss event's TRF, while Lichess sends it.
    saving_trf: bool,
    featured_board: Option<Entity<kchess_ui_board::board::ChessBoard>>,
    schedule: ScrollHandle,
    schedule_area: Measured,
    scrolled_to_now: bool,
    focus: FocusHandle,
    /// Whether the page is on screen: the open event is refreshed only then.
    visible: bool,
    _refresh: Task<()>,
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TournamentsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TournamentsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> TournamentsPage {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Entry code (if any)")
        });
        let accounts = kchess_ui_app::accounts::handle(cx);
        let databases = cx
            .global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .clone();
        let joined = Live::new(calls::JoinedTournaments {}, "tournaments", cx);
        let subscriptions = vec![
            // An event's games, downloaded into a database from here.
            cx.subscribe_in(
                &databases,
                window,
                |_, _, event: &kchess_ui_data::game_db::GameDbEvent, window, cx| {
                    if let kchess_ui_data::game_db::GameDbEvent::TournamentDownloaded {
                        database,
                        added,
                    } = event
                    {
                        window.push_notification(
                            gpui_kit::component::notification::Notification::success(format!(
                                "{} saved to {}",
                                widgets::format_counted(*added as f64, "game", "games"),
                                database.name
                            )),
                            cx,
                        );
                    }
                    cx.notify();
                },
            ),
            cx.observe(&databases, |_, _, cx| cx.notify()),
            cx.observe(&accounts, |_, _, cx| cx.notify()),
            // Another window joined or left a tournament.
            cx.observe(&joined, |_, _, cx| cx.notify()),
            // Return in the entry code joins, as the Join button beside it does.
            cx.subscribe_in(
                &password,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event
                        && this.may_join(cx)
                    {
                        this.join(window, cx);
                    }
                },
            ),
        ];
        let refresh = kchess_ui_app::timer::every(REFRESH_EVERY, cx, |this, cx| {
            if this.refresh_due() {
                this.load_event(cx);
            }
            true
        });
        let clock = Self::tick_clock(cx);
        let mut page = TournamentsPage {
            playable_only: false,
            list: None,
            loading: Default::default(),
            joined,
            open: None,
            password,
            acting: Default::default(),
            saving_trf: false,
            featured_board: None,
            schedule: ScrollHandle::new(),
            schedule_area: Measured::default(),
            scrolled_to_now: false,
            focus: cx.focus_handle(),
            visible: true,
            _refresh: refresh,
            _clock: clock,
            _subscriptions: subscriptions,
        };
        page.refresh(cx);
        page
    }

    /// Between refreshes the top game's side to move keeps losing time: the page is redrawn every
    /// `CLOCK_TICK` while it runs.
    fn tick_clock(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK_TICK).await;
                let alive = this
                    .update(cx, |this, cx| {
                        let running = this.open.as_ref().is_some_and(|open| {
                            open.detail.as_ref().is_some_and(|detail| {
                                detail.summary.status != TournamentStatus::Finished
                                    && detail
                                        .extras
                                        .featured
                                        .as_ref()
                                        .and_then(event::featured_running)
                                        .is_some()
                            })
                        });
                        if running {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    return;
                }
            }
        })
    }

    fn account(cx: &App) -> Option<String> {
        kchess_ui_app::accounts::handle(cx).read(cx).active(cx)
    }

    /// The account's argument: its name, or empty for anonymous lookups.
    fn account_arg(cx: &App) -> OptionalAccount {
        OptionalAccount(Self::account(cx).unwrap_or_default())
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let turn = self.loading.start();
        cx.notify();
        let call = cx.global::<AppCore>().lookup(calls::Tournaments {
            account: Self::account_arg(cx),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                // A later refresh (another account's) owns the list and its spinner now.
                if !this.loading.answered(turn) {
                    return;
                }
                match answer {
                    Ok(list) => {
                        this.list = Some(list);
                        this.open_on_now();
                    }
                    Err(cause) => this.loading.failed("tournaments", &cause),
                }
                cx.notify();
            })
            .ok();
        });
        self.loading.hold(task);
    }

    fn reload_joined(&mut self, cx: &mut Context<Self>) {
        self.joined.update(cx, |live, cx| live.refresh(cx));
    }

    /// The tournaments the core keeps as joined, as last read.
    fn joined<'a>(&self, cx: &'a App) -> &'a [kchess_contracts::types::JoinedTournament] {
        self.joined.read(cx).value().map_or(&[], Vec::as_slice)
    }

    /// Joined from KChess by `account` and not over yet.
    fn is_joined(&self, system: &str, id: &str, account: Option<&str>, cx: &App) -> bool {
        let now = kchess_games::now_ms() as f64;
        let Some(account) = account else {
            return false;
        };
        self.joined(cx).iter().any(|entry| {
            entry.system.as_str() == system
                && entry.id == id
                && entry.joined_by(account)
                && entry.until > now
        })
    }

    /// Show one tournament (`?system=arena&id=…`).
    pub(crate) fn show_event(&mut self, system: &str, id: &str, cx: &mut Context<Self>) {
        let same = self
            .open
            .as_ref()
            .is_some_and(|open| open.system == system && open.id == id);
        if !same {
            self.open = Some(Open::new(system, id));
        }
        self.load_event(cx);
        cx.notify();
    }

    /// A tournament known only by its id (a game's): Swiss if KChess knows it as one, else arena.
    pub(crate) fn show_known_event(&mut self, id: &str, cx: &mut Context<Self>) {
        let swiss = self
            .joined(cx)
            .iter()
            .any(|entry| entry.id == id && entry.system.as_str() == "swiss")
            || self
                .list
                .as_ref()
                .is_some_and(|list| list.swiss.iter().any(|entry| entry.id == id));
        self.show_event(if swiss { "swiss" } else { "arena" }, id, cx);
    }

    fn close_event(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        self.scrolled_to_now = false;
        self.open_on_now();
        cx.notify();
    }

    /// Whether the open event is due a refresh: only while the page is shown, often while it
    /// runs, now and then while it waits to start, never once it has finished.
    fn refresh_due(&self) -> bool {
        self.visible
            && self.open.as_ref().is_some_and(|open| {
                open.detail.as_ref().is_some_and(|detail| {
                    refresh_due(detail.summary.status, open.received.elapsed())
                })
            })
    }

    /// The page left the screen: the open event stops refreshing.
    pub(crate) fn hidden(&mut self) {
        self.visible = false;
    }

    /// The page is back: an open event that is due is refreshed at once.
    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.visible = true;
        if self.refresh_due() {
            self.load_event(cx);
        }
    }

    fn load_event(&mut self, cx: &mut Context<Self>) {
        let account = Self::account_arg(cx);
        let Some(open) = &mut self.open else {
            return;
        };
        let epoch = open.epoch.start();
        let (system, id, page) = (open.system.clone(), open.id.clone(), open.page);
        let call = cx.global::<AppCore>().lookup(calls::Tournament {
            system: system_named(&system),
            id: TournamentId(id.clone()),
            account,
            page: Some(Bounded(page as u64)),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                // Every tournament opened counts from 1: a reply is this one's only if it also
                // names the tournament still open.
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.epoch.is_current(epoch) && open.system == system && open.id == id
                }) else {
                    return;
                };
                let (mut results, mut teams) = (false, false);
                match answer {
                    Ok(detail) => {
                        let running = detail.summary.status != TournamentStatus::Finished;
                        // A running battle's teams move with its standings.
                        teams = detail.team_battle.is_some() && (running || open.teams.is_none());
                        open.detail = Some(detail);
                        open.received = Instant::now();
                        open.error = None;
                        results = open.shows_results() && open.results.is_none();
                    }
                    Err(cause) => {
                        open.error =
                            Some(kchess_ui_app::loading::failure("tournaments", &cause).into())
                    }
                }
                this.show_featured(cx);
                if results {
                    this.load_results(cx);
                }
                if teams {
                    this.load_teams(cx);
                }
                // The core forgets an arena that is over or that you left.
                this.reload_joined(cx);
                cx.notify();
            })
            .ok();
        });
        open.epoch.hold(task);
    }

    fn go_to_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.page = page.max(1);
        if open.shows_results() {
            // The rows read so far may hold the page already; otherwise it loads in their place.
            let wanted = open.page * RESULTS_PAGE;
            let covered = open
                .results
                .as_ref()
                .is_some_and(|rows| rows.len() >= wanted);
            if !covered {
                open.results = None;
                self.load_results(cx);
            }
            cx.notify();
        } else {
            self.load_event(cx);
        }
    }

    /// A finished arena's results down to the page shown: Lichess sends them best first, from the
    /// top, so a later page asks for every place above it too.
    fn load_results(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let turn = open.results_reads.start();
        open.results_error = None;
        let nb = (open.page * RESULTS_PAGE).min(MAX_RESULTS);
        let (system, id) = (open.system.clone(), open.id.clone());
        let call = cx.global::<AppCore>().lookup(calls::TournamentResults {
            id: TournamentId(id.clone()),
            nb: Some(Bounded(nb as u64)),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.results_reads.is_current(turn) && open.system == system && open.id == id
                }) else {
                    return;
                };
                match answer {
                    Ok(results) => open.results = Some(results),
                    Err(cause) => {
                        open.results_error =
                            Some(kchess_ui_app::loading::failure("tournaments", &cause).into())
                    }
                }
                cx.notify();
            })
            .ok();
        });
        open.results_reads.hold(task);
    }

    /// A team battle's teams.
    fn load_teams(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let turn = open.teams_reads.start();
        let (system, id) = (open.system.clone(), open.id.clone());
        let call = cx.global::<AppCore>().lookup(calls::TournamentTeams {
            id: TournamentId(id.clone()),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.teams_reads.is_current(turn) && open.system == system && open.id == id
                }) else {
                    return;
                };
                match answer {
                    Ok(teams) => open.teams = Some(teams),
                    // The teams card says nothing then; the standings still show.
                    Err(cause) => {
                        kchess_ui_app::loading::failure("tournaments", &cause);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        open.teams_reads.hold(task);
    }

    /// Whether the open event can be joined now: not over, not joined yet, playable here and open
    /// to the account, with no action under way.
    fn may_join(&self, cx: &App) -> bool {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.as_ref()) else {
            return false;
        };
        !self.acting.busy()
            && detail.summary.status != TournamentStatus::Finished
            && !self.joined_now(detail, cx)
            && open_to_join(detail)
    }

    /// `join`: with the entry code, if any; a login without the permission asks to reconnect.
    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.clone()) else {
            return;
        };
        let Some(account) = Self::account(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        let password = self.password.read(cx).value().trim().to_string();
        let chosen = self.open.as_ref().map_or(0, |open| open.battle_team);
        let team = battle_team(&detail, chosen).map(TeamId);
        let summary = &detail.summary;
        let join = calls::JoinTournament {
            system: summary.system,
            id: TournamentId(summary.id.clone()),
            account: Username(account),
            password: (!password.is_empty()).then_some(TournamentPassword(password)),
            team,
        };
        self.act(
            join,
            Some(if summary.system == TournamentSystem::Arena {
                format!(
                    "Joined {}. Games open here automatically when you are paired.",
                    summary.name
                )
            } else {
                format!(
                    "Joined {}. Each round's game opens here automatically.",
                    summary.name
                )
            }),
            window,
            cx,
        );
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.clone()) else {
            return;
        };
        let Some(account) = Self::account(cx) else {
            return;
        };
        self.act(
            calls::LeaveTournament {
                system: detail.summary.system,
                id: TournamentId(detail.summary.id.clone()),
                account: Username(account),
            },
            None,
            window,
            cx,
        );
    }

    /// Join or leave, then read the tournament again.
    fn act<C: CoreCall<Answer = Reply<bool>> + Send + 'static>(
        &mut self,
        call: C,
        done: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.acting.busy() {
            return;
        }
        let turn = self.acting.start();
        cx.notify();
        let call = cx.global::<AppCore>().request(call);
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.acting.settle_reply(turn, "tournaments", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(_)) => {
                        this.password
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        if let Some(done) = done {
                            window.push_notification(done, cx);
                        }
                        this.reload_joined(cx);
                        this.load_event(cx);
                    }
                    // Asked to reconnect: `reconnect_notice` says so.
                    Ok(_) => {}
                    // Logged by `settle_reply`; the event shows no failure, so a notification
                    // says it.
                    Err(_) => {
                        if let Some(error) = this.acting.error() {
                            window.push_notification(error.to_string(), cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn ask_connect(window: &mut Window, cx: &mut App) {
        kchess_ui_board::widgets::ask_connect(
            window,
            cx,
            "Connect Lichess to join",
            "Connect your Lichess account to join or create tournaments",
            ("Connect Lichess", "Keep browsing"),
        );
    }

    /// The open event's own actions: join it, or go to your game and leave it.
    fn event_actions(&self, detail: Option<&TournamentDetail>, cx: &App) -> Vec<Action> {
        let Some(detail) = detail else {
            return Vec::new();
        };
        if detail.summary.status == TournamentStatus::Finished || self.acting.busy() {
            return Vec::new();
        }
        if !self.joined_now(detail, cx) {
            return if open_to_join(detail) {
                vec![Action::Join]
            } else {
                Vec::new()
            };
        }
        let mut actions = Vec::new();
        if detail.me.as_ref().is_some_and(|me| me.game_id.is_some()) {
            actions.push(Action::Game);
        }
        actions.push(if detail.summary.system == TournamentSystem::Arena {
            Action::Pause
        } else {
            Action::Withdraw
        });
        actions
    }

    /// Run an action as its button does, if it is still allowed.
    fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::Refresh => self.refresh(cx),
            Action::Create => self.start_create(window, cx),
            Action::Back => self.close_event(cx),
            Action::Join => self.join(window, cx),
            Action::Game => {
                let game = self
                    .open
                    .as_ref()
                    .and_then(|open| open.detail.as_ref())
                    .and_then(|detail| detail.me.as_ref()?.game_id.clone());
                if let Some(id) = game {
                    follow(Link::OnlineGame(id), window, cx);
                }
            }
            Action::Pause | Action::Withdraw => self.leave(window, cx),
            Action::CreateSwiss => self.start_create_swiss(window, cx),
            Action::Download => self.download_games(window, cx),
            Action::SaveTrf => self.save_trf(window, cx),
            Action::Edit => self.edit(window, cx),
            Action::TeamBattle => self.edit_team_battle(window, cx),
            Action::NextRound => self.schedule_round(window, cx),
            Action::End => self.end(window, cx),
            Action::Pairings => self.open_pairings(window, cx),
        }
    }

    fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = Self::account(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        let page = cx.entity().downgrade();
        create::CreateArena::open(account, page, window, cx);
    }

    /// Bulk pairings need two players, each a connected account.
    fn can_pair(cx: &App) -> bool {
        kchess_ui_app::accounts::handle(cx)
            .read(cx)
            .connected()
            .len()
            >= 2
    }

    fn open_pairings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = Self::account(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        pairings::BulkPairings::open(account, window, cx);
    }

    /// An arena or Swiss event was made: show it.
    fn created(
        &mut self,
        created: &TournamentSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.push_notification(format!("Created {}", created.name), cx);
        self.refresh(cx);
        self.show_event(created.system.as_str(), &created.id, cx);
    }

    /// The open event's settings were saved: read it again.
    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notification("Saved", cx);
        self.load_event(cx);
    }

    fn reconnect_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.acting.needs_reconnect() {
            return None;
        }
        let account = Self::account(cx).unwrap_or_default();
        Some(
            widgets::reconnect_banner(
                "tournaments-reconnect",
                format!("Connect @{account} again to allow joining and creating tournaments"),
                false,
            )
            .into_any_element(),
        )
    }
}

impl TournamentsPage {
    /// The page's controls: refresh, the filter and the ways to create or pair.
    fn header_controls(
        &self,
        showing_event: bool,
        failed: bool,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> Div {
        let page = cx.entity().downgrade();
        let choose = move |index: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                page.playable_only = index == 0;
                page.open_on_now();
                cx.notify();
            })
            .ok();
        };
        h_flex()
            .gap(space::S)
            .items_center()
            // First of the controls, so the filter and Create arena keep their places
            // when a list that failed to load offers Try again in its place instead.
            .when(!showing_event && !failed, |row| {
                row.child(
                    Button::new("tournaments-refresh")
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label("Refresh")
                        .loading(self.loading.busy())
                        .disabled(self.loading.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
            })
            .when(!showing_event, |row| {
                row.child(widgets::pills(
                    "tournaments-filter",
                    vec![
                        Pill {
                            icon: None,
                            label: "Playable here".into(),
                            badge: None,
                            disabled: false,
                        },
                        Pill {
                            icon: None,
                            label: "All".into(),
                            badge: None,
                            disabled: false,
                        },
                    ],
                    usize::from(!self.playable_only),
                    choose,
                    true,
                    palette,
                ))
            })
            .when(self.leads_teams(), |row| {
                row.child(
                    Button::new("tournaments-create-swiss")
                        .outline()
                        .icon(icon("plus"))
                        .label("Create Swiss")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.start_create_swiss(window, cx)),
                        ),
                )
            })
            .when(Self::can_pair(cx), |row| {
                row.child(
                    Button::new("tournaments-pairings")
                        .outline()
                        .icon(icon("users"))
                        .label("Bulk pairings")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_pairings(window, cx)),
                        ),
                )
            })
            .child(
                Button::new("tournaments-create")
                    .primary()
                    .icon(icon("plus"))
                    .label("Create arena")
                    .on_click(cx.listener(|this, _, window, cx| this.start_create(window, cx))),
            )
    }
}

impl Render for TournamentsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let showing_event = self.open.is_some();
        let failed = self.list.is_none() && self.loading.error().is_some();
        let header = h_flex()
            .gap(space::S)
            .flex_wrap()
            // The key keeps room for two of its entries a line; when the controls leave it less,
            // they wrap below it rather than squeezing it into a column.
            // The key names the colours of a listed schedule, so it waits for one.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!showing_event && self.list.is_some(), |lead| {
                        lead.min_w(px(320.)).child(timeline::legend(&palette))
                    }),
            )
            // The controls wrap as one group.
            .child(self.header_controls(showing_event, failed, cx, &palette));
        let reconnect = self.reconnect_notice(cx);
        let body = if showing_event {
            self.event_view(cx, &palette)
        } else {
            self.schedule_view(window, cx, &palette)
        };
        div()
            .id("tournaments-page")
            .track_focus(&self.focus)
            // Escape goes back to the list from an event, while no text field has the keys.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.open.is_some()
                    && kchess_ui_board::board::page_has_keys(&this.focus, window, cx)
                    && widgets::is_escape(event)
                {
                    this.close_event(cx);
                    cx.stop_propagation();
                }
            }))
            .takes_keys(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header)
                    .children(reconnect)
                    .child(body),
            )
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        let (id, label, glyph, keywords) = match self {
            Action::Refresh => ("refresh", "Refresh", "refresh-cw", "reload schedule"),
            Action::Create => ("create", "Create arena", "plus", "new tournament host"),
            Action::Back => ("back", "All tournaments", "arrow-left", "schedule list"),
            Action::Join => ("join", "Join", "log-in", "enter tournament"),
            Action::Game => ("game", "Go to your game", "swords", "play pairing"),
            Action::Pause => ("pause", "Pause", "pause", "leave arena"),
            Action::Withdraw => ("withdraw", "Withdraw", "log-out", "leave tournament"),
            Action::CreateSwiss => (
                "create-swiss",
                "Create Swiss",
                "plus",
                "new team tournament",
            ),
            Action::Download => (
                "download",
                "Download games",
                "download",
                "save games database",
            ),
            Action::SaveTrf => ("trf", "Save TRF", "file-text", "fide report export"),
            Action::Edit => ("edit", "Edit", "pencil", "change settings organise"),
            Action::TeamBattle => ("teams", "Teams", "people-team", "team battle organise"),
            Action::NextRound => (
                "next-round",
                "Next round",
                "skip-forward",
                "schedule swiss round",
            ),
            Action::End => ("end", "Cancel event", "circle-x", "terminate end organise"),
            Action::Pairings => (
                "pairings",
                "Bulk pairings",
                "users",
                "schedule games between my accounts start clocks",
            ),
        };
        ActionInfo::new(format!("tournaments:{id}"), label, glyph, keywords)
    }
}

impl PageView for TournamentsPage {
    const INFO: kchess_ui_nav::page::PageInfo = kchess_ui_nav::page::PageInfo {
        page: kchess_ui_nav::page::Page::Tournaments,
        label: "Tournaments",
        short: "Tournaments",
        icon: "trophy",
        group: Some(kchess_ui_nav::page::NavGroup::Lichess),
        keywords: "",
    };

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        TournamentsPage::new(window, cx)
    }

    /// The open tournament refreshes only while Tournaments is shown.
    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |tournaments, cx| tournaments.shown(cx));
        }
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |tournaments, _| tournaments.hidden());
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        let detail = self.open.as_ref()?.detail.as_ref()?;
        Some(detail.summary.name.clone().into())
    }

    /// A tournament another page links to (a team's events on Teams, a game's on Play on
    /// Lichess).
    fn follow(&mut self, link: Link, _window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Tournament { system, id } => self.show_event(system.as_str(), &id, cx),
            Link::TournamentById(id) => self.show_known_event(&id, cx),
            _ => {}
        }
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let Some(open) = &self.open else {
            let mut actions = Vec::new();
            if !self.loading.busy() {
                actions.push(Action::Refresh);
            }
            if self.leads_teams() {
                actions.push(Action::CreateSwiss);
            }
            actions.push(Action::Create);
            if Self::can_pair(cx) {
                actions.push(Action::Pairings);
            }
            return actions;
        };
        // Create arena stays in the header while an event is open.
        let mut actions = vec![Action::Back];
        actions.extend(self.event_actions(open.detail.as_ref(), cx));
        actions.extend(self.tool_actions(open.detail.as_ref(), cx));
        if self.leads_teams() {
            actions.push(Action::CreateSwiss);
        }
        actions.push(Action::Create);
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.run(action, window, cx));
    }
}

/// A tournament's page, by its id.
#[cfg(any(test, feature = "test-support"))]
pub fn open_tournament(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<TournamentsPage>(window, cx, move |page, _, cx| {
        page.show_known_event(&id, cx)
    });
}

/// A tournament named by its system (`arena` or `swiss`) and id, as a pasted link names it.
pub fn open_event(system: &'static str, id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<TournamentsPage>(window, cx, move |page, _, cx| {
        page.show_event(system, &id, cx)
    });
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod unit_tests {
    #[test]
    fn only_a_running_event_refreshes_every_tick_and_a_waiting_one_each_minute() {
        use super::{REFRESH_EVERY, TournamentStatus, WAITING_REFRESH_EVERY, refresh_due};
        use std::time::Duration;
        let tick = REFRESH_EVERY - Duration::from_millis(300);
        assert!(refresh_due(TournamentStatus::Started, tick));
        assert!(!refresh_due(
            TournamentStatus::Started,
            Duration::from_secs(1)
        ));
        // An upcoming event used to be refreshed every tick, for hours before its start.
        assert!(!refresh_due(TournamentStatus::Created, tick));
        assert!(refresh_due(
            TournamentStatus::Created,
            WAITING_REFRESH_EVERY - Duration::from_millis(300)
        ));
        assert!(!refresh_due(
            TournamentStatus::Finished,
            Duration::from_secs(3600)
        ));
    }
}
