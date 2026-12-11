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

use kchess_hack as _;
use kchess_ui::notice::PushNotice as _;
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
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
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

const RESULTS_PAGE: usize = 25;
const MAX_RESULTS: usize = 1000;

const REFRESH_EVERY: Duration = Duration::from_secs(15);
const WAITING_REFRESH_EVERY: Duration = Duration::from_secs(60);
const CLOCK_TICK: Duration = Duration::from_millis(250);

fn refresh_due(status: TournamentStatus, since: Duration) -> bool {
    const SLACK: Duration = Duration::from_secs(2);
    match status {
        TournamentStatus::Started => since + SLACK >= REFRESH_EVERY,
        TournamentStatus::Created => since + SLACK >= WAITING_REFRESH_EVERY,
        TournamentStatus::Finished => false,
    }
}

fn open_to_join(detail: &TournamentDetail) -> bool {
    detail.summary.playable
        && detail
            .verdicts
            .as_ref()
            .is_none_or(|verdicts| verdicts.accepted)
        && !needs_battle_team(detail)
}

fn needs_battle_team(detail: &TournamentDetail) -> bool {
    detail
        .team_battle
        .as_ref()
        .is_some_and(|battle| battle.join_with.is_empty() && detail.me.is_none())
}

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

fn system_named(name: &str) -> TournamentSystem {
    if name == TournamentSystem::Swiss.as_str() {
        TournamentSystem::Swiss
    } else {
        TournamentSystem::Arena
    }
}

struct Open {
    system: String,
    id: String,
    detail: Option<TournamentDetail>,
    received: Instant,
    error: Option<SharedString>,
    page: usize,
    epoch: Epoch,
    results: Option<Vec<TournamentStanding>>,
    results_error: Option<SharedString>,
    results_reads: Epoch,
    teams: Option<Vec<TeamStanding>>,
    teams_reads: Epoch,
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

    fn shows_results(&self) -> bool {
        self.system == "arena"
            && self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.summary.status == TournamentStatus::Finished)
    }
}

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
    Pairings,
}

pub struct TournamentsPage {
    playable_only: bool,
    list: Option<TournamentList>,
    loading: kchess_ui_app::loading::Loading,
    joined: Entity<Live<calls::JoinedTournaments>>,
    open: Option<Open>,
    password: Entity<InputState>,
    acting: kchess_ui_app::loading::Loading,
    saving_trf: bool,
    featured_board: Option<Entity<kchess_ui_board::board::ChessBoard>>,
    schedule: ScrollHandle,
    schedule_area: Measured,
    scrolled_to_now: bool,
    focus: FocusHandle,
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
            cx.subscribe_in(
                &databases,
                window,
                |_, _, event: &kchess_ui_data::game_db::GameDbEvent, window, cx| {
                    if let kchess_ui_data::game_db::GameDbEvent::TournamentDownloaded {
                        database,
                        added,
                    } = event
                    {
                        window.push_notice(
                            kchess_ui::notice::Notice::success(format!(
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
            cx.observe(&joined, |_, _, cx| cx.notify()),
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

    fn tick_clock(cx: &mut Context<Self>) -> Task<()> {
        kchess_ui_app::timer::every(CLOCK_TICK, cx, |this, cx| {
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
            true
        })
    }

    fn account(cx: &App) -> Option<String> {
        kchess_ui_app::accounts::handle(cx).read(cx).active(cx)
    }

    fn account_arg(cx: &App) -> Result<OptionalAccount, kchess_contracts::CoreError> {
        OptionalAccount::new(Self::account(cx).unwrap_or_default())
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let turn = self.loading.start();
        cx.notify();
        let call = cx
            .global::<AppCore>()
            .lookup(Self::account_arg(cx).map(|account| calls::Tournaments { account }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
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

    fn joined<'a>(&self, cx: &'a App) -> &'a [kchess_contracts::types::JoinedTournament] {
        self.joined.read(cx).value().map_or(&[], Vec::as_slice)
    }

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

    fn refresh_due(&self) -> bool {
        self.visible
            && self.open.as_ref().is_some_and(|open| {
                open.detail.as_ref().is_some_and(|detail| {
                    refresh_due(detail.summary.status, open.received.elapsed())
                })
            })
    }

    pub(crate) fn hidden(&mut self) {
        self.visible = false;
    }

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
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::Tournament {
                system: system_named(&system),
                id: TournamentId::new(id.clone())?,
                account: account?,
                page: Some(Bounded::new(page as u64)?),
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.epoch.is_current(epoch) && open.system == system && open.id == id
                }) else {
                    return;
                };
                let (mut results, mut teams) = (false, false);
                match answer {
                    Ok(detail) => {
                        let running = detail.summary.status != TournamentStatus::Finished;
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

    fn load_results(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let turn = open.results_reads.start();
        open.results_error = None;
        let nb = (open.page * RESULTS_PAGE).min(MAX_RESULTS);
        let (system, id) = (open.system.clone(), open.id.clone());
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TournamentResults {
                id: TournamentId::new(id.clone())?,
                nb: Some(Bounded::new(nb as u64)?),
            })
        }));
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

    fn load_teams(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let turn = open.teams_reads.start();
        let (system, id) = (open.system.clone(), open.id.clone());
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TournamentTeams {
                id: TournamentId::new(id.clone())?,
            })
        }));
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

    fn may_join(&self, cx: &App) -> bool {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.as_ref()) else {
            return false;
        };
        !self.acting.busy()
            && detail.summary.status != TournamentStatus::Finished
            && !self.joined_now(detail, cx)
            && open_to_join(detail)
    }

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
        let team = battle_team(&detail, chosen);
        let summary = &detail.summary;
        let join = calls::build(|| {
            Ok(calls::JoinTournament {
                system: summary.system,
                id: TournamentId::new(summary.id.clone())?,
                account: Username::new(account)?,
                password: (!password.is_empty())
                    .then(|| TournamentPassword::new(password))
                    .transpose()?,
                team: team.map(TeamId::new).transpose()?,
            })
        });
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
            calls::build(|| {
                Ok(calls::LeaveTournament {
                    system: detail.summary.system,
                    id: TournamentId::new(detail.summary.id.clone())?,
                    account: Username::new(account)?,
                })
            }),
            None,
            window,
            cx,
        );
    }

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
                            window.push_notice(done, cx);
                        }
                        this.reload_joined(cx);
                        this.load_event(cx);
                    }
                    Ok(_) => {}
                    Err(_) => {
                        if let Some(error) = this.acting.error() {
                            window.push_notice(error.to_string(), cx);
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
            "Connect your Lichess account to join or create tournaments.",
            ("Connect Lichess", "Keep browsing"),
        );
    }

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

    fn created(
        &mut self,
        created: &TournamentSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.push_notice(format!("Created {}", created.name), cx);
        self.refresh(cx);
        self.show_event(created.system.as_str(), &created.id, cx);
    }

    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notice("Saved", cx);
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!showing_event && self.list.is_some(), |lead| {
                        lead.min_w(px(320.)).child(timeline::legend(&palette))
                    }),
            )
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
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Tournaments;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        TournamentsPage::new(window, cx)
    }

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

#[cfg(any(test, feature = "test-support"))]
pub fn open_tournament(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<TournamentsPage>(window, cx, move |page, _, cx| {
        page.show_known_event(&id, cx)
    });
}

pub fn open_event(system: &'static str, id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<TournamentsPage>(window, cx, move |page, _, cx| {
        page.show_event(system, &id, cx)
    });
}

#[cfg(test)]
mod tests;
