//! Puzzles → Lichess stats: the
//! account's puzzle numbers as Lichess reports them — rating, games, the dashboard's first-try
//! share and performance by theme over a period, the rating history, and the Storm and Streak
//! results. Read-only.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{Days, Username};
use kchess_contracts::types::{
    LichessUser, PuzzleDashboard, RatingSeries, Reply, StormDashboard, StormHighs,
};
use kchess_ui_app::log::ResultExt as _;

use super::{Theme, ViewPreference, theme_name};
use crate::chart::{ChartPoint, LineChart};
use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets::{self, Choice};
use kchess_ui::icon;

const PERIODS: [(u32, &str); 4] = [
    (7, "Last 7 days"),
    (30, "Last 30 days"),
    (90, "Last 90 days"),
    (365, "Last year"),
];
const SORTS: [(&str, &str); 3] = [
    ("weak", "Weakest first"),
    ("strong", "Strongest first"),
    ("played", "Most played"),
];
/// Themes tried fewer times say little about strength.
const MIN_ATTEMPTS: u64 = 3;
/// The width of a theme's buttons: Replay and Train.
const ACTIONS: f32 = 150.;

pub enum StatsEvent {
    /// Train a theme.
    Train(String),
    /// Play again the puzzles of a theme failed on Lichess in the last `days` days.
    Replay {
        theme: String,
        days: u32,
    },
    Reconnect,
    /// Another connected account's numbers.
    Account(String),
}

impl EventEmitter<StatsEvent> for PuzzleStats {}

/// One theme of the dashboard: key, attempts, first-try share, performance, and the puzzles
/// failed and not yet solved again.
struct ThemeRow {
    key: String,
    attempts: u64,
    first_try: u64,
    performance: f64,
    unfixed: u64,
}

fn theme_rows(dashboard: &PuzzleDashboard, sort: &str) -> Vec<ThemeRow> {
    let mut rows: Vec<ThemeRow> = dashboard
        .themes
        .iter()
        .map(|(key, theme)| {
            let results = &theme.results;
            let count = |count: Option<i64>| u64::try_from(count.unwrap_or_default()).unwrap_or(0);
            let attempts = count(results.nb);
            let wins = count(results.first_wins);
            let fixed = count(results.replay_wins);
            ThemeRow {
                key: key.clone(),
                attempts,
                first_try: (wins * 100 + attempts / 2)
                    .checked_div(attempts)
                    .unwrap_or(0),
                performance: results.performance.unwrap_or_default() as f64,
                unfixed: attempts.saturating_sub(wins + fixed),
            }
        })
        .collect();
    if sort == "played" {
        rows.sort_by_key(|row| std::cmp::Reverse(row.attempts));
    } else {
        rows.retain(|row| row.attempts >= MIN_ATTEMPTS);
        rows.sort_by(|a, b| {
            let order = a.performance.total_cmp(&b.performance);
            if sort == "weak" {
                order
            } else {
                order.reverse()
            }
        });
    }
    rows.truncate(15);
    rows
}

pub struct PuzzleStats {
    pub(crate) account: String,
    accounts: Vec<String>,
    profile: LichessUser,
    history: Vec<RatingSeries>,
    /// None until read.
    dashboard: Option<PuzzleDashboard>,
    storm: Option<StormDashboard>,
    loading: crate::loading::Loading,
    reconnect: bool,
    sort: &'static str,
    themes: Vec<Theme>,
    chart: Entity<LineChart>,
    days_select: Entity<SelectState<Vec<Choice>>>,
    sort_select: Entity<SelectState<Vec<Choice>>>,
    account_select: Entity<SelectState<Vec<Choice>>>,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleStats {
    pub fn new(themes: Vec<Theme>, window: &mut Window, cx: &mut Context<Self>) -> PuzzleStats {
        let days = crate::prefs::get(cx).puzzle_dashboard_days.unwrap_or(30);
        let select =
            |items: Vec<Choice>, chosen: String, window: &mut Window, cx: &mut Context<Self>| {
                let state = cx.new(|cx| SelectState::new(items, None, window, cx));
                state.update(cx, |state, cx| {
                    state.set_selected_value(&SharedString::from(chosen), window, cx)
                });
                state
            };
        let days_select = select(
            PERIODS
                .iter()
                .map(|(value, label)| Choice::new(value.to_string(), *label))
                .collect(),
            days.to_string(),
            window,
            cx,
        );
        let sort_select = select(
            SORTS
                .iter()
                .map(|(value, label)| Choice::new(*value, *label))
                .collect(),
            "weak".into(),
            window,
            cx,
        );
        let account_select = select(Vec::new(), String::new(), window, cx);
        let subscriptions = vec![
            cx.subscribe(
                &days_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::PuzzleDashboardDays(Some(
                                value.parse::<u32>().unwrap_or(30),
                            )),
                        );
                        this.load(cx);
                    }
                },
            ),
            cx.subscribe(
                &sort_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.sort = SORTS
                            .iter()
                            .find(|(key, _)| *key == value.as_ref())
                            .map_or("weak", |(key, _)| *key);
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &account_select,
                |_, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        cx.emit(StatsEvent::Account(value.to_string()));
                    }
                },
            ),
        ];
        PuzzleStats {
            account: String::new(),
            accounts: Vec::new(),
            profile: LichessUser::default(),
            history: Vec::new(),
            dashboard: None,
            storm: None,
            loading: Default::default(),
            reconnect: false,
            sort: "weak",
            themes,
            chart: cx.new(|_| LineChart::new(CHART_HEIGHT, |rating| format!("{}", rating.round()))),
            days_select,
            sort_select,
            account_select,
            _subscriptions: subscriptions,
        }
    }

    /// Shown for `account` among the connected `accounts`.
    pub fn shown(
        &mut self,
        account: String,
        accounts: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if accounts != self.accounts {
            let items: Vec<Choice> = accounts
                .iter()
                .map(|name| Choice::new(name.clone(), name.clone()))
                .collect();
            self.account_select
                .update(cx, |state, cx| state.set_items(items, window, cx));
            self.accounts = accounts;
        }
        let chosen = account.clone();
        self.account_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(chosen), window, cx)
        });
        self.account = account;
        self.load(cx);
    }

    /// Profile, rating history, dashboard and Storm results together.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let who = self.account.clone();
        if who.is_empty() {
            self.profile = LichessUser::default();
            self.history = Vec::new();
            self.dashboard = None;
            self.storm = None;
            self.loading.stop();
            cx.notify();
            return;
        }
        let turn = self.loading.start();
        self.reconnect = false;
        cx.notify();
        let days = crate::prefs::get(cx).puzzle_dashboard_days.unwrap_or(30);
        let core = cx.global::<AppCore>().clone();
        let calls = (
            core.request(calls::Profile {
                username: Username(who.clone()),
            }),
            core.request(calls::RatingHistory {
                username: Username(who.clone()),
            }),
            core.request(calls::PuzzleDashboard {
                account: Username(who.clone()),
                days: Days(days),
            }),
            core.request(calls::StormDashboard {
                username: Username(who.clone()),
                days: Days(30),
            }),
        );
        cx.spawn(async move |this, cx| {
            let (profile, history, dashboard, storm) =
                (calls.0.await, calls.1.await, calls.2.await, calls.3.await);
            this.update(cx, |this, cx| {
                if !this.loading.answered(turn) {
                    return;
                }
                // The dashboard below is the page's answer; these fill in beside it, so a failure
                // leaves its part empty and is logged.
                this.profile = profile.warn_on_err().unwrap_or_default();
                this.history = history.warn_on_err().unwrap_or_default();
                this.storm = storm.warn_on_err();
                match dashboard {
                    Ok(Reply::NeedsReconnect) => {
                        this.dashboard = None;
                        this.reconnect = true;
                    }
                    Ok(Reply::Done(board)) => this.dashboard = Some(board),
                    Err(cause) => {
                        this.dashboard = None;
                        this.loading.failed("puzzles", &cause);
                    }
                }
                this.draw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The puzzle rating history on the chart.
    fn draw(&mut self, cx: &mut Context<Self>) {
        let points = self.puzzle_points();
        let format = |millis: f64, pattern: &str| {
            crate::dates::utc_format(millis, pattern).unwrap_or_default()
        };
        let years =
            points.len() > 1 && points[points.len() - 1].0 - points[0].0 > 400. * 86_400_000.;
        let (low, high) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), (_, rating)| {
                (low.min(*rating), high.max(*rating))
            });
        let chart_points = points
            .iter()
            .map(|(date, rating)| ChartPoint {
                value: *rating,
                short: format(*date, if years { "%b %y" } else { "%b %-d" }).into(),
                long: format(*date, "%b %-d, %Y").into(),
            })
            .collect();
        let domain = if points.is_empty() {
            (0., 1.)
        } else {
            (low - 15., high + 15.)
        };
        let summary = format!(
            "Puzzle rating history from {} to {}",
            low.round(),
            high.round()
        );
        self.chart
            .update(cx, |chart, cx| chart.set(chart_points, domain, summary, cx));
        cx.notify();
    }

    /// The puzzle rating's history as UTC times and ratings.
    fn puzzle_points(&self) -> Vec<(f64, f64)> {
        self.history
            .iter()
            .find(|series| series.is_puzzles())
            .map(crate::rating_history::series_points)
            .unwrap_or_default()
    }

    fn point_count(&self) -> usize {
        self.history
            .iter()
            .find(|series| series.is_puzzles())
            .map_or(0, |series| series.points.len())
    }
}

/// The rating chart's height, which its place keeps while it loads and without points.
const CHART_HEIGHT: Pixels = px(220.);

fn stat(
    index: usize,
    label: &str,
    value: String,
    sub: Option<AnyElement>,
    palette: &Palette,
) -> impl IntoElement {
    widgets::card(palette)
        .id(("puzzle-stat", index))
        .test_support()
        .flex_1()
        .min_w(px(150.))
        .gap(px(4.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(28.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.highlighted)
                .child(value),
        )
        .children(sub.map(|sub| {
            div()
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .child(sub)
        }))
}

/// Storm high scores, the best Storm and Streak, and recent Storm days.
pub fn storm_card(storm: &StormDashboard, profile: &LichessUser, palette: &Palette) -> Div {
    let label = |text: &str| {
        div()
            .text_size(px(12.))
            .text_color(palette.text_muted)
            .child(text.to_string())
    };
    let value = |value: Option<i64>| {
        div()
            .text_size(px(20.))
            .font_weight(FontWeight::MEDIUM)
            .child(value.map_or_else(|| "—".to_string(), |n| n.to_string()))
    };
    let highs = h_flex().flex_wrap().gap(px(16.)).children(
        [
            (
                "Today",
                (|high: &StormHighs| high.day) as fn(&StormHighs) -> Option<i64>,
            ),
            ("This week", |high| high.week),
            ("This month", |high| high.month),
            ("All time", |high| high.all_time),
        ]
        .map(|(text, high)| {
            v_flex()
                .min_w(px(110.))
                .gap(px(2.))
                .child(label(text))
                .child(value(high(&storm.high)))
        }),
    );
    let best = |text: &str, perf: &str| {
        v_flex()
            .min_w(px(110.))
            .gap(px(2.))
            .child(label(text))
            .child(value(profile.perfs.get(perf).and_then(|perf| perf.score)))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(format!(
                        "{} runs",
                        widgets::format_count(
                            profile
                                .perfs
                                .get(perf)
                                .and_then(|perf| perf.runs)
                                .unwrap_or_default() as f64
                        )
                    )),
            )
    };
    let days = &storm.days[..storm.days.len().min(8)];
    let table = storm_days(days, palette);
    widgets::card(palette)
        .gap(px(12.))
        .child(widgets::heading("Your results on Lichess", palette))
        .child(label("Storm high scores"))
        .child(highs)
        .child(
            h_flex()
                .flex_wrap()
                .gap(px(16.))
                .child(best("Storm best", "storm"))
                .child(best("Streak best", "streak")),
        )
        .child(table)
}

/// Recent Storm days: runs, best score, accuracy and best combo.
fn storm_days(days: &[kchess_contracts::types::StormDay], palette: &Palette) -> AnyElement {
    if days.is_empty() {
        widgets::hint("No Storm runs on Lichess in the last 30 days", palette).into_any_element()
    } else {
        let cell = |text: String, width: f32| div().w(px(width)).child(text);
        v_flex()
            .text_size(px(13.))
            .child(
                h_flex()
                    .pb(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(cell("DAY".into(), 110.))
                    .child(cell("RUNS".into(), 70.))
                    .child(cell("BEST SCORE".into(), 100.))
                    .child(cell("ACCURACY".into(), 90.))
                    .child(cell("BEST COMBO".into(), 100.)),
            )
            .children(days.iter().map(|day| {
                let tried = day.moves + day.errors;
                let accuracy = if tried > 0 {
                    (day.moves as f64 / tried as f64 * 100.).round()
                } else {
                    0.
                };
                h_flex()
                    .py(px(4.))
                    .border_t_1()
                    .border_color(palette.border)
                    .child(cell(day.id.replace('/', "-"), 110.))
                    .child(cell(day.runs.to_string(), 70.))
                    .child(cell(day.score.to_string(), 100.))
                    .child(cell(format!("{accuracy}%"), 90.))
                    .child(cell(day.combo.to_string(), 100.))
            }))
            .into_any_element()
    }
}

impl Render for PuzzleStats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let page = |content: AnyElement| {
            div()
                .id("puzzle-stats")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .gap(px(16.))
                        .px(kchess_ui_nav::play_layout::side_padding(window))
                        .pt(px(20.))
                        .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                        .child(content),
                )
        };
        if self.account.is_empty() {
            return page(
                widgets::card(&palette)
                    .py(px(30.))
                    .child(
                        widgets::empty_state(
                            icon("user-plus"),
                            "No Lichess account connected",
                            None,
                            &palette,
                        )
                        .child(
                            h_flex()
                                .mt(px(12.))
                                .child(widgets::connect_lichess("stats-connect", cx)),
                        ),
                    )
                    .into_any_element(),
            );
        }
        let days = crate::prefs::get(cx).puzzle_dashboard_days.unwrap_or(30);
        let controls = self.render_controls(cx);
        let stats = self.render_stats(days, &palette);
        let chart_card = self.render_chart_card(&palette);
        let themes_body = self.render_themes_body(days, &palette, cx);
        let themes_card = widgets::card(&palette)
            .flex_1()
            .min_w(px(300.))
            .gap(px(8.))
            .child(
                h_flex()
                    .justify_between()
                    .gap(px(8.))
                    // The hint wraps beside the select, which keeps its width.
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(widgets::heading("Themes", &palette))
                            .child(widgets::hint(
                                format!("Where you are strongest and weakest, last {days} days"),
                                &palette,
                            )),
                    )
                    .child(
                        div().w(px(150.)).flex_none().child(
                            Select::new(&self.sort_select)
                                .small()
                                .accessibility_label("Sort themes"),
                        ),
                    ),
            )
            .child(themes_body);
        let stacked = window.viewport_size().width < px(900.);
        page(
            v_flex()
                .gap(px(16.))
                .child(controls)
                .child(stats)
                .child(
                    if stacked {
                        v_flex()
                    } else {
                        h_flex().items_start()
                    }
                    .gap(px(16.))
                    .child(chart_card)
                    .child(themes_card),
                )
                .into_any_element(),
        )
    }
}

impl PuzzleStats {
    /// The account and period, and Refresh.
    fn render_controls(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .justify_end()
            .gap(px(8.))
            .when(self.accounts.len() > 1, |row| {
                row.child(
                    div().w(px(160.)).child(
                        Select::new(&self.account_select)
                            .small()
                            .accessibility_label("Account"),
                    ),
                )
            })
            .child(
                div().w(px(140.)).child(
                    Select::new(&self.days_select)
                        .small()
                        .accessibility_label("Period"),
                ),
            )
            .child(
                Button::new("stats-refresh")
                    .outline()
                    .small()
                    .icon(icon("refresh-cw"))
                    .label("Refresh")
                    .loading(self.loading.busy())
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
    }

    /// The rating, puzzles played, first-try share and performance.
    fn render_stats(&self, days: u32, palette: &Palette) -> Div {
        let perf = self
            .profile
            .perfs
            .get("puzzle")
            .cloned()
            .unwrap_or_default();
        let global = self
            .dashboard
            .as_ref()
            .map(|dashboard| dashboard.global.clone())
            .unwrap_or_default();
        let first_try = global
            .nb
            .filter(|nb| *nb > 0)
            .map(|nb| (global.first_wins.unwrap_or_default() as f64 / nb as f64 * 100.).round());
        let progress = perf.prog.filter(|prog| *prog != 0);
        // A card without a line under its number is as tall as its neighbours.
        h_flex()
            .flex_wrap()
            .items_stretch()
            .gap(px(12.))
            .child(stat(
                0,
                "Puzzle rating",
                perf.rating.map_or_else(
                    || "—".into(),
                    |rating| format!("{rating}{}", if perf.prov == Some(true) { "?" } else { "" }),
                ),
                Some(match progress {
                    Some(prog) => div()
                        .text_color(if prog > 0 { palette.win } else { palette.loss })
                        .child(format!(
                            "{} {} recently",
                            if prog > 0 { "▲" } else { "▼" },
                            prog.abs()
                        ))
                        .into_any_element(),
                    None => div().child(" ").into_any_element(),
                }),
                palette,
            ))
            .child(stat(
                1,
                "Puzzles played",
                perf.games
                    .map_or_else(|| "—".into(), |games| widgets::format_count(games as f64)),
                None,
                palette,
            ))
            .child(stat(
                2,
                "Solved first try",
                first_try.map_or_else(|| "—".into(), |share| format!("{share}%")),
                Some(div().child(format!("Last {days} days")).into_any_element()),
                palette,
            ))
            .child(stat(
                3,
                "Performance",
                global
                    .performance
                    .map_or_else(|| "—".into(), |n| n.to_string()),
                Some(
                    div()
                        .child(match global.nb {
                            Some(nb) => widgets::format_counted(nb as f64, "puzzle", "puzzles"),
                            None => format!("Last {days} days"),
                        })
                        .into_any_element(),
                ),
                palette,
            ))
    }

    /// The rating history; its place keeps its height while it loads and without one.
    fn render_chart_card(&self, palette: &Palette) -> Div {
        widgets::card(palette)
            .flex_1()
            .min_w(px(300.))
            .gap(px(8.))
            .child(widgets::heading("Puzzle rating history", palette))
            // The chart's place keeps its height while the history loads and without one: the
            // card grew by the chart as it came and pushed the themes under it down.
            .child(
                div()
                    .id("puzzle-rating-area")
                    .test_support()
                    .h(CHART_HEIGHT)
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|area| {
                        if self.point_count() >= 2 {
                            area.child(self.chart.clone())
                        } else if self.loading.busy() {
                            area.child(widgets::loading("Loading…", palette))
                        } else {
                            area.child(widgets::empty_state(
                                icon("chart-line"),
                                "No rating history yet",
                                None,
                                palette,
                            ))
                        }
                    }),
            )
    }

    /// The themes, strongest and weakest, or why there are none to show.
    fn render_themes_body(&self, days: u32, palette: &Palette, cx: &Context<Self>) -> AnyElement {
        let rows = self
            .dashboard
            .as_ref()
            .map(|dashboard| theme_rows(dashboard, self.sort))
            .unwrap_or_default();
        if self.reconnect {
            widgets::empty_state(
                icon("key-round"),
                "Lichess needs your permission",
                Some("Reconnect this account to load puzzle statistics".into()),
                palette,
            )
            .child(
                h_flex().mt(px(8.)).child(
                    Button::new("stats-reconnect")
                        .primary()
                        .icon(icon("log-in"))
                        .label("Reconnect")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(StatsEvent::Reconnect))),
                ),
            )
            .into_any_element()
        } else if let Some(error) = self.loading.error() {
            div()
                .text_size(px(13.))
                .text_color(palette.error)
                .child(error.clone())
                .into_any_element()
        } else if self.dashboard.is_none() && self.loading.busy() {
            // Not "Nothing in this period" while the period's puzzles are on their way.
            widgets::loading("Loading…", palette).into_any_element()
        } else if rows.is_empty() {
            widgets::empty_state(
                icon("puzzle"),
                "Nothing in this period",
                Some("Solve some puzzles on Lichess or in rated mode here, then refresh".into()),
                palette,
            )
            .into_any_element()
        } else {
            let cell = |width: f32| div().w(px(width)).text_right();
            v_flex()
                .text_size(px(13.))
                .child(
                    h_flex()
                        .pb(px(6.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(div().flex_1().child("THEME"))
                        .child(cell(60.).child("PLAYED"))
                        .child(cell(76.).child("FIRST TRY"))
                        .child(cell(60.).child("PERF"))
                        .child(div().w(px(ACTIONS))),
                )
                .children(
                    rows.into_iter()
                        .enumerate()
                        .map(|(index, row)| self.theme_row(index, row, days, palette, cx)),
                )
                .into_any_element()
        }
    }

    /// One theme: played, first try and performance, Replay its failed puzzles, and Train.
    fn theme_row(
        &self,
        index: usize,
        row: ThemeRow,
        days: u32,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let cell = |width: f32| div().w(px(width)).text_right();
        let key = row.key.clone();
        let replay = (row.unfixed > 0).then(|| {
            let theme = row.key.clone();
            Button::new(("stats-replay", index))
                .ghost()
                .small()
                .label(format!("Replay {}", row.unfixed))
                .accessibility_label(format!(
                    "Replay {}",
                    widgets::format_counted(row.unfixed as f64, "failed puzzle", "failed puzzles")
                ))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(StatsEvent::Replay {
                        theme: theme.clone(),
                        days,
                    })
                }))
        });
        h_flex()
            .py(px(4.))
            .border_t_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(theme_name(&row.key, &self.themes)),
            )
            .child(cell(60.).child(row.attempts.to_string()))
            .child(cell(76.).child(format!("{}%", row.first_try)))
            .child(cell(60.).child(row.performance.to_string()))
            .child(
                h_flex()
                    .w(px(ACTIONS))
                    .justify_end()
                    .children(replay)
                    .child(
                        Button::new(("stats-train", index))
                            .ghost()
                            .small()
                            .label("Train")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(StatsEvent::Train(key.clone()))
                            })),
                    ),
            )
    }
}

impl PuzzleStats {
    /// Storm stats for the Rush tab: Connect without an account, then the results. Read from
    /// `stats` while Rush draws, so nothing here changes it.
    pub fn storm_panel(stats: &Entity<Self>, cx: &App, palette: &Palette) -> AnyElement {
        let this = stats.read(cx);
        if this.account.is_empty() {
            return widgets::card(palette)
                .gap(px(12.))
                .child(widgets::heading("Your results on Lichess", palette))
                .child(
                    widgets::empty_state(
                        icon("user-plus"),
                        "No Lichess account connected",
                        None,
                        palette,
                    )
                    .child(
                        h_flex()
                            .mt(px(8.))
                            .child(widgets::connect_lichess("storm-connect", cx)),
                    ),
                )
                .into_any_element();
        }
        if this.loading.busy() && this.storm.is_none() {
            return widgets::card(palette)
                .gap(px(12.))
                .child(widgets::heading("Your results on Lichess", palette))
                .child(crate::widgets::loading("Loading from Lichess…", palette))
                .into_any_element();
        }
        storm_card(
            &this.storm.clone().unwrap_or_default(),
            &this.profile,
            palette,
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::theme_rows;
    use serde_json::json;

    /// The rating chart's place is the chart's height while the history loads and once it has
    /// come: the card held "No rating history yet" until then, then grew by the chart and pushed
    /// the themes under it down.
    #[gpui_kit::test]
    fn the_rating_chart_keeps_its_place_as_it_loads(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use gpui_kit::test::TestWindowExt as _;
        use kchess_contracts::types::RatingSeries;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let window = app
            .cx()
            .add_window(|window, cx| super::PuzzleStats::new(Vec::new(), window, cx));
        let height = |app: &mut kchess_ui_board::testing::Started| {
            app.cx()
                .update_window(window.into(), |_, window, cx| {
                    window.render_frame(cx);
                    window.find("puzzle-rating-area").bounds().size.height
                })
                .expect("the window")
        };
        let turn = window
            .update(app.cx(), |stats, _, cx| {
                stats.account = "alice".into();
                let turn = stats.loading.start();
                cx.notify();
                turn
            })
            .expect("the window");
        let loading = height(&mut app);
        window
            .update(app.cx(), |stats, _, cx| {
                assert!(stats.loading.answered(turn));
                stats.history = vec![RatingSeries {
                    name: "Puzzles".into(),
                    points: vec![[2026, 10, 1, 1500], [2026, 10, 15, 1540]],
                }];
                stats.draw(cx);
            })
            .expect("the window");
        assert_eq!(loading, height(&mut app));
    }

    #[test]
    fn themes_sort_by_strength_and_leave_out_the_rarely_tried() {
        let dashboard = serde_json::from_value(json!({ "themes": {
            "fork": { "results": { "nb": 10, "firstWins": 5, "replayWins": 2,
                                   "performance": 1500 } },
            "pin": { "results": { "nb": 4, "firstWins": 4, "performance": 1900 } },
            "skewer": { "results": { "nb": 2, "firstWins": 0, "performance": 1100 } },
        }}))
        .expect("a dashboard");
        let weak: Vec<String> = theme_rows(&dashboard, "weak")
            .into_iter()
            .map(|row| row.key)
            .collect();
        assert_eq!(weak, vec!["fork", "pin"]);
        let strong: Vec<String> = theme_rows(&dashboard, "strong")
            .into_iter()
            .map(|row| row.key)
            .collect();
        assert_eq!(strong, vec!["pin", "fork"]);
        let played = theme_rows(&dashboard, "played");
        assert_eq!(played.len(), 3);
        assert_eq!(played[0].key, "fork");
        assert_eq!(played[0].first_try, 50);
        // Five failed, two of them solved since: three to replay.
        assert_eq!(played[0].unfixed, 3);
        assert_eq!(played[1].unfixed, 0);
    }
}
