//! Create a Swiss event for a team the active account leads, or edit one it made: the arena form's
//! fields (`create`), with rounds and the wait between them in place of a length.

use futures::FutureExt as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::check::{SWISS_CLOCK_SECONDS, TeamId, TournamentId, Username};
use kchess_contracts::types::{NewSwiss, Reply, TournamentDetail, TournamentTeam};

use super::TournamentsPage;
use super::create::next_round_hour;
use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets::{self, Choice};

/// Increments offered, in seconds (Lichess takes 0 to 120).
const INCREMENTS: [u32; 13] = [0, 1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 90, 120];
/// Rounds offered (Lichess takes 3 to 100).
const ROUNDS: [u32; 20] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 20, 25, 30, 40, 50, 75, 100,
];
/// Lichess picks the wait between rounds.
const AUTOMATIC: i64 = -1;
/// Each round waits to be started (Next round).
const BY_HAND: i64 = 99_999_999;
/// Waits between rounds offered, in seconds.
const WAITS: [i64; 12] = [
    AUTOMATIC, 10, 30, 60, 120, 300, 600, 1800, 3600, 86_400, 604_800, BY_HAND,
];

fn clock_label(seconds: u32) -> String {
    format!(
        "{} min",
        crate::widgets::clock_minutes(f64::from(seconds) / 60.)
    )
}

fn wait_label(seconds: i64) -> String {
    match seconds {
        AUTOMATIC => "Automatic".into(),
        BY_HAND => "Start each round by hand".into(),
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86_400 => format!("{} h", s / 3600),
        s if s < 604_800 => format!("{} days", s / 86_400).replace("1 days", "1 day"),
        _ => "1 week".into(),
    }
}

type Choices = Entity<SelectState<Vec<Choice>>>;

/// A Swiss event to create (for a team) or to edit (by its id).
enum Target {
    Team,
    Event(String),
}

pub struct SwissForm {
    account: String,
    page: WeakEntity<TournamentsPage>,
    target: Target,
    team: Choices,
    name: Entity<InputState>,
    clock: Choices,
    increment: Choices,
    rounds: Choices,
    wait: Choices,
    variant: Choices,
    start_at: Entity<InputState>,
    password: Entity<InputState>,
    description: Entity<TextareaState>,
    rated: bool,
    /// An event being edited that has begun: its start is not offered.
    started: bool,
    saving: crate::loading::Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl SwissForm {
    /// A new Swiss event for one of `teams`, which the account leads.
    pub fn create(
        account: String,
        teams: Vec<TournamentTeam>,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| SwissForm::new(account, teams, page, None, window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title("Create a Swiss event")
                .w(px(560.))
                .child(view.clone())
        });
    }

    /// A Swiss event the account made, its form filled in with its settings.
    pub fn edit(
        account: String,
        page: WeakEntity<TournamentsPage>,
        detail: &TournamentDetail,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| SwissForm::new(account, Vec::new(), page, Some(detail), window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog.title("Edit Swiss").w(px(560.)).child(view.clone())
        });
    }

    fn new(
        account: String,
        teams: Vec<TournamentTeam>,
        page: WeakEntity<TournamentsPage>,
        editing: Option<&TournamentDetail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SwissForm {
        let summary = editing.map(|detail| &detail.summary);
        let whole = |value: &serde_json::Number| value.as_f64().unwrap_or_default() as i64;
        let mut select = |items: Vec<Choice>, chosen: String| {
            let state = cx.new(|cx| SelectState::new(items, None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            state
        };
        let first_team = teams
            .first()
            .map(|team| team.id.clone())
            .unwrap_or_default();
        let team = select(
            teams
                .iter()
                .map(|team| Choice::new(team.id.clone(), team.name.clone()))
                .collect(),
            first_team,
        );
        let clock = select(
            SWISS_CLOCK_SECONDS
                .iter()
                .filter(|seconds| **seconds > 0)
                .map(|seconds| Choice::new(seconds.to_string(), clock_label(*seconds)))
                .collect(),
            summary.map_or("600".into(), |summary| {
                whole(&summary.clock.limit).to_string()
            }),
        );
        let increment = select(
            INCREMENTS
                .iter()
                .map(|s| Choice::new(s.to_string(), format!("+{s} s")))
                .collect(),
            summary.map_or("5".into(), |summary| {
                whole(&summary.clock.increment).to_string()
            }),
        );
        let rounds = select(
            ROUNDS
                .iter()
                .map(|n| Choice::new(n.to_string(), n.to_string()))
                .collect(),
            summary
                .and_then(|summary| summary.nb_rounds.as_ref())
                .map_or("7".into(), |rounds| whole(rounds).to_string()),
        );
        let wait = select(
            WAITS
                .iter()
                .map(|s| Choice::new(s.to_string(), wait_label(*s)))
                .collect(),
            AUTOMATIC.to_string(),
        );
        let variant = select(
            kchess_domain::variant::Variant::ALL
                .iter()
                .map(|variant| Choice::new(variant.as_str(), variant.label()))
                .collect(),
            summary.map_or("standard".into(), |summary| summary.variant.clone()),
        );
        let start = match summary {
            Some(summary) => crate::dates::local_format(summary.starts_at as f64, "%Y-%m-%d %H:%M"),
            None => next_round_hour(&jiff::ZonedDateTime::now()),
        };
        let start_at = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD HH:MM")
                .default_value(start)
        });
        let name = summary.map_or(String::new(), |summary| summary.name.clone());
        let subscriptions = vec![cx.observe(&start_at, |_, _, cx| cx.notify())];
        let (name, password, description) = text_fields(name, window, cx);
        SwissForm {
            account,
            page,
            target: match summary {
                Some(summary) => Target::Event(summary.id.clone()),
                None => Target::Team,
            },
            team,
            name,
            clock,
            increment,
            rounds,
            wait,
            variant,
            start_at,
            password,
            description,
            rated: summary.is_none_or(|summary| summary.rated),
            started: summary.is_some_and(|summary| {
                summary.status != kchess_contracts::types::TournamentStatus::Created
            }),
            saving: Default::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    fn number<T: std::str::FromStr + Default>(select: &Choices, cx: &App) -> T {
        Self::chosen(select, cx).parse().unwrap_or_default()
    }

    /// The start typed, when it is in the future; none for an event that has begun.
    fn start(&self, cx: &App) -> Option<f64> {
        if self.started {
            return None;
        }
        let soon = kchess_games::now_ms() + 60_000.;
        crate::dates::parse_start(&self.start_at.read(cx).value()).filter(|at| *at >= soon)
    }

    fn start_problem(&self, cx: &App) -> Option<SharedString> {
        (!self.started && self.start(cx).is_none())
            .then_some(SharedString::new_static("Pick a start time in the future"))
    }

    fn swiss(&self, cx: &App) -> NewSwiss {
        let filled = |text: String| Some(text).filter(|text| !text.is_empty());
        let wait: i64 = Self::number(&self.wait, cx);
        NewSwiss {
            name: filled(self.name.read(cx).value().trim().to_string()),
            clock_limit: Self::number(&self.clock, cx),
            clock_increment: Self::number(&self.increment, cx),
            nb_rounds: Self::number(&self.rounds, cx),
            starts_at: self.start(cx).map(|at| at as i64),
            round_interval: (wait != AUTOMATIC).then_some(wait),
            variant: Variant::from_key(&Self::chosen(&self.variant, cx))
                .unwrap_or(Variant::Standard),
            rated: self.rated,
            password: filled(self.password.read(cx).value().to_string()),
            description: filled(self.description.read(cx).value().trim().to_string()),
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving.busy() || self.start_problem(cx).is_some() {
            return;
        }
        let turn = self.saving.start();
        self.reconnect = false;
        cx.notify();
        let account = Username(self.account.clone());
        let swiss = self.swiss(cx);
        let call = match &self.target {
            Target::Event(id) => cx
                .global::<AppCore>()
                .request(calls::UpdateSwiss {
                    account,
                    id: TournamentId(id.clone()),
                    swiss,
                })
                .boxed_local(),
            Target::Team => cx
                .global::<AppCore>()
                .request(calls::CreateSwiss {
                    account,
                    team: TeamId(Self::chosen(&self.team, cx)),
                    swiss,
                })
                .boxed_local(),
        };
        let editing = matches!(self.target, Target::Event(_));
        let page = self.page.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle(turn, "tournaments", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(saved)) => {
                        window.close_dialog(cx);
                        page.update(cx, |page, cx| {
                            if editing {
                                page.edited(window, cx)
                            } else {
                                page.created(&saved, window, cx)
                            }
                        })
                        .ok();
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

impl SwissForm {
    /// The variant, and the start time until the tournament has started.
    fn render_variant_start(&self, problem: Option<SharedString>, palette: &Palette) -> Div {
        let started = self.started;
        h_flex()
            .gap(px(16.))
            .child(
                widgets::field(
                    "Variant",
                    Select::new(&self.variant).accessibility_label("Variant"),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .when(!started, |row| {
                row.child(
                    widgets::field(
                        "Start time",
                        Input::new(&self.start_at).aria_label("Start time"),
                        problem,
                        palette,
                    )
                    .flex_1(),
                )
            })
    }

    /// Rated or casual.
    fn render_rated(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .justify_between()
            .text_size(px(14.))
            .child("Rated")
            .child(
                Switch::new("swiss-rated")
                    .large()
                    .checked(self.rated)
                    .accessibility_label("Rated")
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.rated = *checked;
                        cx.notify();
                    })),
            )
    }
}

/// The Swiss's name, entry code and description fields.
fn text_fields(
    name: String,
    window: &mut Window,
    cx: &mut Context<SwissForm>,
) -> (
    Entity<InputState>,
    Entity<InputState>,
    Entity<TextareaState>,
) {
    (
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Leave empty for a random name")
                .default_value(name)
        }),
        cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Players need it to join")
        }),
        cx.new(|cx| TextareaState::new(window, cx).rows(2)),
    )
}

impl Render for SwissForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let problem = self.start_problem(cx);
        let invalid = problem.is_some();
        let creating = matches!(self.target, Target::Team);
        let pair = |a: Div, b: Div| h_flex().gap(px(16.)).child(a.flex_1()).child(b.flex_1());
        v_flex()
            .gap(px(14.))
            .when(creating, |form| {
                form.child(widgets::field(
                    "Team",
                    Select::new(&self.team).accessibility_label("Team"),
                    None,
                    &palette,
                ))
            })
            .child(widgets::field(
                "Name",
                Input::new(&self.name).aria_label("Name"),
                None,
                &palette,
            ))
            .child(pair(
                widgets::field(
                    "Clock",
                    Select::new(&self.clock).accessibility_label("Clock"),
                    None,
                    &palette,
                ),
                widgets::field(
                    "Increment",
                    Select::new(&self.increment).accessibility_label("Increment"),
                    None,
                    &palette,
                ),
            ))
            .child(pair(
                widgets::field(
                    "Rounds",
                    Select::new(&self.rounds).accessibility_label("Rounds"),
                    None,
                    &palette,
                ),
                widgets::field(
                    "Between rounds",
                    Select::new(&self.wait).accessibility_label("Between rounds"),
                    None,
                    &palette,
                ),
            ))
            .child(self.render_variant_start(problem, &palette))
            .child(widgets::field(
                "Entry code",
                widgets::secret_input(&self.password, "Entry code", cx),
                None,
                &palette,
            ))
            .child(widgets::field(
                "Description",
                Textarea::new(&self.description).aria_label("Description"),
                None,
                &palette,
            ))
            .child(self.render_rated(cx))
            .when(self.reconnect, |form| {
                form.child(widgets::reconnect_banner(
                    "swiss-reconnect",
                    format!(
                        "Connect @{} again to allow creating tournaments",
                        self.account
                    ),
                    true,
                ))
            })
            .child(super::organise::dialog_buttons(
                "swiss",
                if creating {
                    ("Create Swiss", "plus")
                } else {
                    ("Save", "check")
                },
                self.saving.error().cloned(),
                self.saving.busy(),
                invalid,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                &palette,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{AUTOMATIC, BY_HAND, clock_label, wait_label};

    #[test]
    fn choices_read_like_lichess() {
        assert_eq!(clock_label(30), "½ min");
        assert_eq!(clock_label(600), "10 min");
        assert_eq!(wait_label(AUTOMATIC), "Automatic");
        assert_eq!(wait_label(BY_HAND), "Start each round by hand");
        assert_eq!(wait_label(30), "30 s");
        assert_eq!(wait_label(1800), "30 min");
        assert_eq!(wait_label(86_400), "1 day");
        assert_eq!(wait_label(604_800), "1 week");
    }
}
