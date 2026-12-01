//! An event's tools: its games into a database, a Swiss event's TRF, and for the account that made
//! it, editing it, a team battle's teams, a Swiss round's start and ending it.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, TeamIds, TournamentId, Username};
use kchess_contracts::types::{Reply, TournamentDetail, TournamentStatus, TournamentSystem};

use super::{Action, TournamentsPage};
use crate::assets::icon;
use crate::core::AppCore;
use crate::game_db::GameDbHandle;
use crate::pages::database;
use crate::theme::Palette;
use crate::widgets::{self, Choice};

/// How many leaders of each team may score in a team battle, as Lichess offers them.
const LEADERS: [u64; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20];

/// "Connect @name again to allow …", with Reconnect, which closes the dialog it is in first.
pub(super) fn reconnect_banner(id: &'static str, account: &str, allow: &str) -> AnyElement {
    widgets::StatusBanner::new(
        widgets::Tone::Alert,
        icon("key-round"),
        "Lichess needs a new permission".into(),
    )
    .detail(format!("Connect @{account} again to allow {allow}").into())
    .extra(
        h_flex()
            .child(
                Button::new(id)
                    .small()
                    .outline()
                    .icon(icon("log-in"))
                    .label("Reconnect")
                    .on_click(|_, window, cx| {
                        window.close_dialog(cx);
                        crate::accounts::handle(cx)
                            .update(cx, |accounts, cx| accounts.connect(window, cx))
                    }),
            )
            .into_any_element(),
    )
    .into_any_element()
}

impl TournamentsPage {
    /// Whether the active account made the event.
    pub(super) fn made_here(detail: &TournamentDetail, cx: &App) -> bool {
        match (&detail.created_by, Self::account(cx)) {
            (Some(maker), Some(account)) => maker.eq_ignore_ascii_case(&account),
            _ => false,
        }
    }

    /// Whether the account leads a team it may create Swiss events for.
    pub(super) fn leads_teams(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|list| !list.led_teams.is_empty())
    }

    /// The open event's tools: its games once it has begun, a Swiss event's TRF, and for the
    /// account that made it while it runs, Edit, a team battle's Teams, a Swiss event's Next
    /// round, and Cancel event.
    pub(super) fn tool_actions(&self, detail: Option<&TournamentDetail>, cx: &App) -> Vec<Action> {
        let Some(detail) = detail else {
            return Vec::new();
        };
        let summary = &detail.summary;
        let swiss = summary.system == TournamentSystem::Swiss;
        let mut actions = Vec::new();
        if summary.status != TournamentStatus::Created {
            actions.push(Action::Download);
            if swiss {
                actions.push(Action::SaveTrf);
            }
        }
        if summary.status != TournamentStatus::Finished && Self::made_here(detail, cx) {
            actions.push(Action::Edit);
            if detail.team_battle.is_some() {
                actions.push(Action::TeamBattle);
            }
            if swiss {
                actions.push(Action::NextRound);
            }
            actions.push(Action::End);
        }
        actions
    }

    /// A row of the open event's tools, when it has any.
    pub(super) fn tools(&self, detail: &TournamentDetail, cx: &mut Context<Self>) -> Option<Div> {
        let actions = self.tool_actions(Some(detail), cx);
        if actions.is_empty() {
            return None;
        }
        let downloading = cx.global::<GameDbHandle>().0.read(cx).busy();
        Some(
            h_flex()
                .gap(px(8.))
                .flex_wrap()
                .children(actions.into_iter().map(|action| {
                    let (id, label, glyph) = match action {
                        Action::Download => ("tournament-download", "Download games", "download"),
                        Action::SaveTrf => ("tournament-trf", "Save TRF", "file-text"),
                        Action::Edit => ("tournament-edit", "Edit", "pencil"),
                        Action::TeamBattle => ("tournament-teams", "Teams", "users"),
                        Action::NextRound => {
                            ("tournament-next-round", "Next round", "skip-forward")
                        }
                        _ => ("tournament-end", "Cancel event", "circle-x"),
                    };
                    let busy = match action {
                        Action::Download => downloading,
                        Action::SaveTrf => self.saving_trf,
                        Action::End => self.busy,
                        _ => false,
                    };
                    Button::new(id)
                        .small()
                        .outline()
                        .when(action == Action::End, |button| button.danger())
                        .icon(icon(glyph))
                        .label(label)
                        .loading(busy)
                        .disabled(busy)
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.run(action, window, cx)),
                        )
                })),
        )
    }

    fn open_detail(&self) -> Option<TournamentDetail> {
        self.open.as_ref().and_then(|open| open.detail.clone())
    }

    /// Asks which database, then downloads the event's games into it.
    pub(super) fn download_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open_detail() else {
            return;
        };
        let (system, id) = (detail.summary.system, detail.summary.id.clone());
        let ask = database::target::Ask {
            title: "Download games",
            choices: database::target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(),
                None,
            ),
            kind: "Database",
            first: None,
            name: detail.summary.name.clone(),
            confirm: "Download".to_string(),
            glyph: "download",
        };
        // The picker closes itself before handing over the choice.
        database::target::open(ask, window, cx, move |into, name, _, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| {
                db.install_tournament(system, id.clone(), into.clone(), name.clone(), cx)
            });
        });
    }

    /// Saves the open Swiss event's Tournament Report File where the person picks.
    pub(super) fn save_trf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open_detail() else {
            return;
        };
        if self.saving_trf {
            return;
        }
        self.saving_trf = true;
        cx.notify();
        let name = format!(
            "{}.trf",
            kchess_board::export::file_name(&detail.summary.name)
        );
        let call = cx.global::<AppCore>().request(calls::SwissTrf {
            id: TournamentId(detail.summary.id.clone()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let saved = match call.await {
                Ok(text) => match cx.update(|_, cx| crate::export::save_text(&name, text, cx)) {
                    Ok(saving) => saving.await,
                    Err(_) => None,
                },
                Err(cause) => Some(Err(kchess_app::loading::failure("tournaments", &cause))),
            };
            this.update_in(cx, |this, window, cx| {
                this.saving_trf = false;
                match saved {
                    Some(Ok(())) => window.push_notification("Saved the TRF", cx),
                    Some(Err(cause)) => window.push_notification(
                        Notification::error(cause).title("Could not save the TRF"),
                        cx,
                    ),
                    None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The form the event was made with, filled in with its settings.
    pub(super) fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) = (self.open_detail(), Self::account(cx)) else {
            return;
        };
        let page = cx.entity().downgrade();
        if detail.summary.system == TournamentSystem::Arena {
            super::create::CreateArena::edit(account, page, &detail, window, cx);
        } else {
            super::swiss::SwissForm::edit(account, page, &detail, window, cx);
        }
    }

    pub(super) fn start_create_swiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = Self::account(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        let teams = self
            .list
            .as_ref()
            .map(|list| list.led_teams.clone())
            .unwrap_or_default();
        if teams.is_empty() {
            return;
        }
        let page = cx.entity().downgrade();
        super::swiss::SwissForm::create(account, teams, page, window, cx);
    }

    /// Which teams play the open team battle, and how many leaders of each score.
    pub(super) fn edit_team_battle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) = (self.open_detail(), Self::account(cx)) else {
            return;
        };
        let Some(battle) = detail.team_battle.clone() else {
            return;
        };
        let page = cx.entity().downgrade();
        let id = detail.summary.id.clone();
        let view = cx.new(|cx| TeamBattleForm::new(account, id, &battle, page, window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog.title("Teams").w(px(460.)).child(view.clone())
        });
    }

    /// When the open Swiss event's next round starts.
    pub(super) fn schedule_round(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) = (self.open_detail(), Self::account(cx)) else {
            return;
        };
        let page = cx.entity().downgrade();
        let id = detail.summary.id.clone();
        let view = cx.new(|cx| NextRound::new(account, id, page, window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog.title("Next round").w(px(420.)).child(view.clone())
        });
    }

    /// Ends the open event, once the person confirms.
    pub(super) fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) = (self.open_detail(), Self::account(cx)) else {
            return;
        };
        let page = cx.entity().downgrade();
        let summary = detail.summary.clone();
        widgets::confirm_danger(
            window,
            cx,
            format!("Cancel {}?", summary.name),
            "It ends for every player now, and cannot be started again",
            "Cancel event",
            move |window, cx| {
                let call = calls::TerminateTournament {
                    system: summary.system,
                    id: TournamentId(summary.id.clone()),
                    account: Username(account.clone()),
                };
                page.update(cx, |page, cx| {
                    page.act(
                        call,
                        Some(format!("Cancelled {}", summary.name)),
                        window,
                        cx,
                    )
                })
                .ok();
            },
        );
    }
}

/// A team battle's teams, one id a line, and how many leaders of each score.
pub struct TeamBattleForm {
    account: String,
    id: String,
    page: WeakEntity<TournamentsPage>,
    teams: Entity<TextareaState>,
    leaders: Entity<SelectState<Vec<Choice>>>,
    saving: crate::loading::Loading,
    reconnect: bool,
}

impl TeamBattleForm {
    fn new(
        account: String,
        id: String,
        battle: &kchess_contracts::types::TeamBattle,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TeamBattleForm {
        let listed: Vec<String> = battle.teams.iter().map(|team| team.id.clone()).collect();
        let teams = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .default_value(listed.join("\n"))
        });
        let leaders = cx.new(|cx| {
            SelectState::new(
                LEADERS
                    .iter()
                    .map(|n| Choice::new(n.to_string(), n.to_string()))
                    .collect::<Vec<_>>(),
                None,
                window,
                cx,
            )
        });
        let chosen = battle
            .nb_leaders
            .as_ref()
            .and_then(serde_json::Number::as_u64)
            .unwrap_or(5);
        leaders.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(chosen.to_string()), window, cx)
        });
        TeamBattleForm {
            account,
            id,
            page,
            teams,
            leaders,
            saving: Default::default(),
            reconnect: false,
        }
    }

    /// The team ids typed, one a line or separated by commas.
    fn team_ids(&self, cx: &App) -> Vec<String> {
        self.teams
            .read(cx)
            .value()
            .split(['\n', ','])
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving.busy() {
            return;
        }
        let teams =
            match kchess_contracts::check::check::<TeamIds>(serde_json::json!(self.team_ids(cx))) {
                Ok(teams) => teams,
                Err(refusal) => {
                    self.saving.refuse(refusal);
                    cx.notify();
                    return;
                }
            };
        let leaders = self
            .leaders
            .read(cx)
            .selected_value()
            .and_then(|value| value.parse().ok())
            .unwrap_or(5);
        let turn = self.saving.start();
        self.reconnect = false;
        cx.notify();
        let call = cx.global::<AppCore>().request(calls::UpdateTeamBattle {
            account: Username(self.account.clone()),
            id: TournamentId(self.id.clone()),
            teams,
            leaders: Bounded(leaders),
        });
        let page = self.page.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle(turn, "tournaments", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(_)) => {
                        window.close_dialog(cx);
                        page.update(cx, |page, cx| page.edited(window, cx)).ok();
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for TeamBattleForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        v_flex()
            .gap(px(14.))
            .child(widgets::field(
                "Team ids",
                Textarea::new(&self.teams).aria_label("Team ids"),
                None,
                &palette,
            ))
            .child(widgets::field(
                "Leaders who score",
                Select::new(&self.leaders).accessibility_label("Leaders who score"),
                None,
                &palette,
            ))
            .when(self.reconnect, |form| {
                form.child(reconnect_banner(
                    "team-battle-reconnect",
                    &self.account,
                    "organising tournaments",
                ))
            })
            .child(dialog_buttons(
                "team-battle",
                ("Save", "check"),
                self.saving.error().cloned(),
                self.saving.busy(),
                false,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                &palette,
            ))
    }
}

/// Cancel and the confirm button (its icon `glyph`), with the failure beside them.
pub(super) fn dialog_buttons(
    id: &'static str,
    (confirm, glyph): (&'static str, &'static str),
    error: Option<SharedString>,
    busy: bool,
    disabled: bool,
    submit: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> impl IntoElement {
    widgets::dialog_footer(
        error.map(|error| (id, error)),
        None,
        [
            Button::new((id, 1usize))
                .ghost()
                .label("Cancel")
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element(),
            Button::new((id, 2usize))
                .primary()
                .icon(icon(glyph))
                .label(confirm)
                .loading(busy)
                .disabled(busy || disabled)
                .on_click(submit)
                .into_any_element(),
        ],
        palette,
    )
}

/// When a Swiss event's next round starts.
pub struct NextRound {
    account: String,
    id: String,
    page: WeakEntity<TournamentsPage>,
    at: Entity<InputState>,
    saving: crate::loading::Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl NextRound {
    fn new(
        account: String,
        id: String,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NextRound {
        let next_hour = super::create::next_round_hour(&jiff::ZonedDateTime::now());
        let at = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD HH:MM")
                .default_value(next_hour)
        });
        let subscriptions = vec![cx.observe(&at, |_, _, cx| cx.notify())];
        NextRound {
            account,
            id,
            page,
            at,
            saving: Default::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    /// The time typed, when it is in the future.
    fn date(&self, cx: &App) -> Option<f64> {
        let soon = kchess_games::now_ms() + 60_000.;
        super::create::parse_start(&self.at.read(cx).value()).filter(|at| *at >= soon)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(date) = self.date(cx) else {
            return;
        };
        if self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        self.reconnect = false;
        cx.notify();
        let call = cx.global::<AppCore>().request(calls::ScheduleSwissRound {
            account: Username(self.account.clone()),
            id: TournamentId(self.id.clone()),
            date: Bounded(date as u64),
        });
        let page = self.page.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle(turn, "tournaments", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(_)) => {
                        window.close_dialog(cx);
                        page.update(cx, |page, cx| page.edited(window, cx)).ok();
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for NextRound {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let problem = self
            .date(cx)
            .is_none()
            .then_some(SharedString::new_static("Pick a time in the future"));
        let invalid = problem.is_some();
        v_flex()
            .gap(px(14.))
            .child(widgets::field(
                "Starts",
                Input::new(&self.at).aria_label("Next round starts"),
                problem,
                &palette,
            ))
            .when(self.reconnect, |form| {
                form.child(reconnect_banner(
                    "next-round-reconnect",
                    &self.account,
                    "organising tournaments",
                ))
            })
            .child(dialog_buttons(
                "next-round",
                ("Schedule", "check"),
                self.saving.error().cloned(),
                self.saving.busy(),
                invalid,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                &palette,
            ))
    }
}
