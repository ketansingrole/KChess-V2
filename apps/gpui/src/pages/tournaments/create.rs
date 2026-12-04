//! Create an arena run by the active account on Lichess, or edit one it made.

use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::check::{TournamentId, Username};
use kchess_contracts::types::{NewArena, Reply, TournamentDetail, TournamentStatus};

use super::TournamentsPage;
use crate::assets::icon;
use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::{self, Choice};

/// `ARENA_CLOCK_MINUTES` (without 0), `ARENA_INCREMENTS`, `ARENA_DURATIONS`, `ARENA_WAIT_MINUTES`.
pub(super) const CLOCKS: [f64; 20] = [
    0.25, 0.5, 0.75, 1., 1.5, 2., 3., 4., 5., 6., 7., 8., 10., 15., 20., 25., 30., 40., 50., 60.,
];
pub(super) const INCREMENTS: [f64; 16] = [
    0., 1., 2., 3., 4., 5., 6., 7., 10., 15., 20., 25., 30., 40., 50., 60.,
];
const DURATIONS: [f64; 28] = [
    20., 25., 30., 35., 40., 45., 50., 55., 60., 70., 80., 90., 100., 110., 120., 150., 180., 210.,
    240., 270., 300., 330., 360., 420., 480., 540., 600., 720.,
];
const WAITS: [f64; 10] = [1., 2., 3., 5., 10., 15., 20., 30., 45., 60.];
const LATER: &str = "later";

fn minutes_label(minutes: f64) -> String {
    format!("{} min", crate::widgets::clock_minutes(minutes))
}

fn duration_label(minutes: f64) -> String {
    if minutes < 60. || minutes % 60. != 0. {
        format!("{minutes} min")
    } else {
        format!("{} h", minutes / 60.)
    }
}

/// A number's choice value ("1.5").
fn key(value: f64) -> String {
    value.to_string()
}

/// The first round hour at least an hour of real time after `now`, as a set start reads it:
/// across a daylight-saving change it is a time the clock shows, never one it skips. Rounding
/// down instead offered 15:00 at 14:59:50, which passed while the form was being filled in and
/// left its button refusing the start (Linux CI, 2026-12-01).
pub(super) fn next_round_hour(now: &jiff::ZonedDateTime) -> String {
    let up = jiff::ZonedDateTimeRound::new()
        .smallest(jiff::Unit::Hour)
        .mode(jiff::RoundMode::Ceil);
    now.checked_add(jiff::Span::new().hours(1))
        .and_then(|next| next.round(up))
        .map(|next| next.strftime("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

type Choices = Entity<SelectState<Vec<Choice>>>;

/// The arena being edited.
struct Editing {
    id: String,
    /// It has begun: its start stays as it is.
    started: bool,
    starts_at: i64,
}

/// "Club Night" of "Club Night Arena": Lichess adds " Arena" to the name it was given.
fn given_name(full: &str) -> &str {
    full.strip_suffix(" Arena").unwrap_or(full)
}

pub struct CreateArena {
    account: String,
    page: WeakEntity<TournamentsPage>,
    name: Entity<InputState>,
    clock: Choices,
    increment: Choices,
    duration: Choices,
    variant: Choices,
    start: Choices,
    start_at: Entity<InputState>,
    password: Entity<InputState>,
    description: Entity<TextareaState>,
    rated: bool,
    /// The tournament's creation, while Lichess answers.
    creating: crate::loading::Loading,
    reconnect: bool,
    editing: Option<Editing>,
    _subscriptions: Vec<Subscription>,
}

impl CreateArena {
    /// Edit an arena the account made, its form filled in with the arena's settings.
    pub fn edit(
        account: String,
        page: WeakEntity<TournamentsPage>,
        detail: &TournamentDetail,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| CreateArena::new(account, page, Some(detail), window, cx));
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog.title("Edit arena").w(px(560.)).child(view.clone())
        });
    }

    pub fn open(
        account: String,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| CreateArena::new(account, page, None, window, cx));
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title("Create an arena")
                .w(px(560.))
                .child(view.clone())
        });
    }

    fn new(
        account: String,
        page: WeakEntity<TournamentsPage>,
        editing: Option<&TournamentDetail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CreateArena {
        let summary = editing.map(|detail| &detail.summary);
        let seconds = |value: &serde_json::Number| value.as_f64().unwrap_or_default();
        let mut select = |items: Vec<Choice>, chosen: String| {
            let state = cx.new(|cx| SelectState::new(items, None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            state
        };
        let clock = select(
            CLOCKS
                .iter()
                .map(|m| Choice::new(key(*m), minutes_label(*m)))
                .collect(),
            summary.map_or(key(3.), |summary| key(seconds(&summary.clock.limit) / 60.)),
        );
        let increment = select(
            INCREMENTS
                .iter()
                .map(|s| Choice::new(key(*s), format!("+{s} s")))
                .collect(),
            summary.map_or(key(2.), |summary| key(seconds(&summary.clock.increment))),
        );
        let duration = select(
            DURATIONS
                .iter()
                .map(|m| Choice::new(key(*m), duration_label(*m)))
                .collect(),
            summary
                .and_then(|summary| summary.minutes.as_ref())
                .map_or(key(60.), |minutes| key(seconds(minutes))),
        );
        let variant = select(
            kchess_domain::variant::Variant::ALL
                .iter()
                .map(|variant| Choice::new(variant.as_str(), variant.label()))
                .collect(),
            summary.map_or("standard".into(), |summary| summary.variant.clone()),
        );
        let start = select(
            WAITS
                .iter()
                .map(|m| Choice::new(key(*m), format!("In {m} min")))
                .chain(std::iter::once(Choice::new(LATER, "At a set time")))
                .collect(),
            // An arena being edited keeps its start.
            if summary.is_some() {
                LATER.into()
            } else {
                key(5.)
            },
        );
        // A set start defaults to the next round hour, or an edited arena's own.
        let next_hour = match summary {
            Some(summary) => crate::dates::local_format(summary.starts_at as f64, "%Y-%m-%d %H:%M"),
            None => next_round_hour(&jiff::ZonedDateTime::now()),
        };
        let start_at = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD HH:MM")
                .default_value(next_hour)
        });
        let mut subscriptions: Vec<Subscription> = [&clock, &increment, &variant, &start]
            .into_iter()
            .map(|select| cx.observe(select, |_, _, cx| cx.notify()))
            .collect();
        subscriptions.push(cx.observe(&start_at, |_, _, cx| cx.notify()));
        let name = summary.map_or(String::new(), |summary| {
            given_name(&summary.name).to_string()
        });
        let description = editing
            .and_then(|detail| detail.description.clone())
            .unwrap_or_default();
        let (name, password, description) = text_fields(name, description, window, cx);
        CreateArena {
            account,
            page,
            name,
            clock,
            increment,
            duration,
            variant,
            start,
            start_at,
            password,
            description,
            rated: summary.is_none_or(|summary| summary.rated),
            creating: Default::default(),
            reconnect: false,
            editing: summary.map(|summary| Editing {
                id: summary.id.clone(),
                started: summary.status != TournamentStatus::Created,
                starts_at: summary.starts_at,
            }),
            _subscriptions: subscriptions,
        }
    }

    fn number(select: &Choices, cx: &App) -> f64 {
        select
            .read(cx)
            .selected_value()
            .and_then(|value| value.parse().ok())
            .unwrap_or_default()
    }

    fn later(&self, cx: &App) -> bool {
        self.start
            .read(cx)
            .selected_value()
            .is_some_and(|value| value.as_ref() == LATER)
    }

    fn start_problem(&self, cx: &App) -> Option<&'static str> {
        if !self.later(cx) || self.started() {
            return None;
        }
        let soon = kchess_games::now_ms() + 60_000.;
        match crate::dates::parse_start(&self.start_at.read(cx).value()) {
            Some(at) if at >= soon => None,
            _ => Some("Pick a start time in the future"),
        }
    }

    /// Lichess lets third-party apps play only Rapid and Classical arena games.
    fn playable_here(&self, cx: &App) -> bool {
        kchess_domain::records::time_control::can_board_seek(
            Self::number(&self.clock, cx),
            Self::number(&self.increment, cx),
        )
    }

    /// An arena being edited that has begun: its start is not offered.
    fn started(&self) -> bool {
        self.editing.as_ref().is_some_and(|editing| editing.started)
    }

    fn arena(&self, cx: &App) -> NewArena {
        let filled = |text: String| Some(text).filter(|text| !text.is_empty());
        let later = self.later(cx);
        let kept_start = self
            .editing
            .as_ref()
            .filter(|editing| editing.started)
            .map(|editing| editing.starts_at);
        NewArena {
            name: filled(self.name.read(cx).value().trim().to_string()),
            clock_time: Self::number(&self.clock, cx),
            clock_increment: Self::number(&self.increment, cx),
            minutes: Self::number(&self.duration, cx),
            wait_minutes: (!later && kept_start.is_none()).then(|| Self::number(&self.start, cx)),
            start_date: kept_start.or_else(|| {
                later
                    .then(|| crate::dates::parse_start(&self.start_at.read(cx).value()))
                    .flatten()
                    .map(|at| at as i64)
            }),
            variant: self
                .variant
                .read(cx)
                .selected_value()
                .and_then(|key| Variant::from_key(key))
                .unwrap_or(Variant::Standard),
            rated: self.rated,
            password: filled(self.password.read(cx).value().to_string()),
            description: filled(self.description.read(cx).value().trim().to_string()),
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.busy() || self.start_problem(cx).is_some() {
            return;
        }
        let turn = self.creating.start();
        self.reconnect = false;
        cx.notify();
        let account = Username(self.account.clone());
        let arena = self.arena(cx);
        let call = match &self.editing {
            Some(editing) => cx
                .global::<AppCore>()
                .request(calls::UpdateTournament {
                    account,
                    id: TournamentId(editing.id.clone()),
                    arena,
                })
                .boxed_local(),
            None => cx
                .global::<AppCore>()
                .request(calls::CreateTournament { account, arena })
                .boxed_local(),
        };
        let editing = self.editing.is_some();
        let page = self.page.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.creating.settle(turn, "tournaments", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(created)) => {
                        window.close_dialog(cx);
                        page.update(cx, |page, cx| {
                            if editing {
                                page.edited(window, cx)
                            } else {
                                page.created(&created, window, cx)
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

impl CreateArena {
    /// What went wrong, Cancel, and Create or Save.
    fn render_footer(
        &self,
        blocked: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        crate::widgets::dialog_footer(
            self.creating
                .error()
                .cloned()
                .map(|error| ("arena-error", error)),
            None,
            [
                Button::new("arena-cancel")
                    .ghost()
                    .label("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx))
                    .into_any_element(),
                Button::new("arena-create")
                    .primary()
                    .icon(icon(if self.editing.is_some() {
                        "check"
                    } else {
                        "plus"
                    }))
                    .label(if self.editing.is_some() {
                        "Save"
                    } else {
                        "Create arena"
                    })
                    .loading(self.creating.busy())
                    .disabled(blocked || self.creating.busy())
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                    .into_any_element(),
            ],
            palette,
        )
    }
}

/// The arena's name, entry code and description fields.
fn text_fields(
    name: String,
    description: String,
    window: &mut Window,
    cx: &mut Context<CreateArena>,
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
        cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(2)
                .default_value(description)
        }),
    )
}

impl Render for CreateArena {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let later = self.later(cx);
        let started = self.started();
        let problem = self.start_problem(cx);
        let playable = self.playable_here(cx);
        let pair = |a: Div, b: Div| h_flex().gap(px(16.)).child(a.flex_1()).child(b.flex_1());
        v_flex()
            .gap(px(14.))
            .child(widgets::field("Name", Input::new(&self.name).aria_label("Name"), None, &palette))
            .child(pair(
                widgets::field("Clock", Select::new(&self.clock).accessibility_label("Clock"), None, &palette),
                widgets::field("Increment", Select::new(&self.increment).accessibility_label("Increment"), None, &palette),
            ))
            .child(pair(
                widgets::field("Duration", Select::new(&self.duration).accessibility_label("Duration"), None, &palette),
                widgets::field("Variant", Select::new(&self.variant).accessibility_label("Variant"), None, &palette),
            ))
            .when(!started, |form| form.child(if later {
                pair(
                    widgets::field("Starts", Select::new(&self.start).accessibility_label("Starts"), None, &palette),
                    widgets::field(
                        "Start time",
                        Input::new(&self.start_at).aria_label("Start time"),
                        problem.map(SharedString::from),
                        &palette,
                    ),
                )
            } else {
                widgets::field("Starts", Select::new(&self.start).accessibility_label("Starts"), None, &palette)
            }))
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
            .child(
                h_flex()
                    .justify_between()
                    .text_size(px(14.))
                    .child("Rated")
                    .child(
                        Switch::new("arena-rated")
                            .large()
                            .checked(self.rated)
                            .accessibility_label("Rated")
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.rated = *checked;
                                cx.notify();
                            })),
                    ),
            )
            .when(!playable, |form| {
                form.child(
                    h_flex()
                        .gap(px(8.))
                        .p(px(12.))
                        .rounded(radii::BOX)
                        .bg(palette.accented)
                        .text_size(px(13.))
                        .child(icon("eye").size(px(16.)).flex_none())
                        .child(div().flex_1().min_w_0().child(
                            "KChess can play only Rapid and Classical arena games; players will join faster ones on Lichess",
                        )),
                )
            })
            .when(self.reconnect, |form| {
                form.child(widgets::reconnect_banner(
                    "arena-reconnect",
                    format!("Connect @{} again to allow creating tournaments", self.account),
                    true,
                ))
            })
            .child(self.render_footer(problem.is_some(), &palette, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{duration_label, given_name, minutes_label, next_round_hour};

    #[test]
    fn an_edited_arenas_name_is_the_one_it_was_given() {
        assert_eq!(given_name("Club Night Arena"), "Club Night");
        assert_eq!(given_name("Arena of Champions"), "Arena of Champions");
    }

    #[test]
    fn choices_read_like_lichess() {
        assert_eq!(minutes_label(0.5), "½ min");
        assert_eq!(minutes_label(3.), "3 min");
        assert_eq!(duration_label(90.), "90 min");
        assert_eq!(duration_label(120.), "2 h");
    }

    #[test]
    fn the_next_round_hour_is_an_hour_away_and_skips_the_spring_forward_gap() {
        let zone = jiff::tz::TimeZone::get("America/New_York").unwrap();
        let at = |day, hour, minute, second| {
            jiff::civil::date(2026, 3, day)
                .at(hour, minute, second, 0)
                .to_zoned_datetime(zone.clone())
                .unwrap()
        };
        // Seconds before an hour, the start is still an hour away, not seconds.
        assert_eq!(next_round_hour(&at(9, 14, 59, 50)), "2026-03-09 16:00");
        assert_eq!(next_round_hour(&at(9, 14, 0, 0)), "2026-03-09 15:00");
        // 00:30 plus an hour is 01:30; the next round hour, 02:00, never happens that night.
        assert_eq!(next_round_hour(&at(8, 0, 30, 0)), "2026-03-08 03:00");
        // 01:30 EST plus an hour is 03:30 EDT.
        assert_eq!(next_round_hour(&at(8, 1, 30, 0)), "2026-03-08 04:00");
    }
}
