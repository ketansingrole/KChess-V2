//! Insights: an account's synced games (Lichess or Chess.com) broken down by colour,
//! speed, opponent, length, clock, day, time of day, ending and opening, with time use from the
//! games' clocks and the endgames the tablebases decide, filtered by speed, period and rated or
//! casual. A player whose games were downloaded (Database → Player's games) is offered beside
//! the accounts, and their report is worked out from that database (`gameDbInsights`).

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::DatabaseId;
use kchess_contracts::types::{
    Blunders, DatabaseSource, EndgameRecord, EndgameReport, GameRecord, InsightsFilters,
    InsightsQuery, InsightsReport, OpeningRecord, Speed, StructureRecord, StructureReport,
    TacticsReport, TimeUseReport,
};
use kchess_domain::time_use::Phase;
use kchess_domain::variant::Variant;
use kchess_ui::icon;
use kchess_ui::theme::{self, Palette};
use kchess_ui_app::accounts;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::loading::Loading;
use kchess_ui_board::game::variant_label;
use kchess_ui_board::game_db::GameDbHandle;
use kchess_ui_board::widgets::{self, Choice, KeyboardFocus as _, Pressable as _};
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{NavGroup, Page, PageInfo, PageView};
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};

const SPEEDS: [(&str, &str); 6] = [
    ("all", "All speeds"),
    ("bullet", "Bullet"),
    ("blitz", "Blitz"),
    ("rapid", "Rapid"),
    ("classical", "Classical"),
    ("correspondence", "Correspondence"),
];
const PERIODS: [(&str, &str); 4] = [
    ("all", "All time"),
    ("30", "Last 30 days"),
    ("90", "Last 90 days"),
    ("365", "Last year"),
];
const RATED: [(&str, &str); 3] = [
    ("all", "Rated and casual"),
    ("rated", "Rated only"),
    ("casual", "Casual only"),
];
/// How the account choice names a downloaded player: before their database's id, which no
/// account name can start with.
const PLAYER: &str = "db:";
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn record(record: &GameRecord) -> (f64, f64, f64) {
    (record.win as f64, record.draw as f64, record.loss as f64)
}

/// Four-hour blocks read better than 24 thin rows.
fn by_time(hours: &[GameRecord]) -> Vec<(String, (f64, f64, f64))> {
    (0..24)
        .step_by(4)
        .map(|start| {
            let mut sum = (0., 0., 0.);
            for hour in hours.iter().skip(start).take(4) {
                let (win, draw, loss) = record(hour);
                sum = (sum.0 + win, sum.1 + draw, sum.2 + loss);
            }
            (format!("{start:02}:00–{:02}:00", start + 4), sum)
        })
        .collect()
}

/// The best and weakest openings of at least five games, by score.
fn best_and_weakest(openings: &[OpeningRecord]) -> Option<(String, String)> {
    let score = |entry: &OpeningRecord| {
        let (win, draw, _) = record(&entry.record);
        (win + draw / 2.) / entry.record.total as f64
    };
    let mut enough: Vec<&OpeningRecord> = openings
        .iter()
        .filter(|entry| entry.record.total >= 5)
        .collect();
    enough.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let (top, bottom) = (enough.first()?, enough.last()?);
    (!std::ptr::eq(*top, *bottom)).then(|| (top.name.clone(), bottom.name.clone()))
}

/// Results of the games where the player's clock fell under a tenth of its start, and of the
/// rest; none without clocked games.
fn by_clock(time: Option<&TimeUseReport>) -> Vec<(String, (f64, f64, f64))> {
    let Some(time) = time else {
        return Vec::new();
    };
    [
        ("Short of time", time.trouble),
        ("Time to spare", time.spare),
    ]
    .into_iter()
    .filter(|(_, part)| part.total > 0)
    .map(|(label, part)| (label.to_string(), record(&part)))
    .collect()
}

/// Seconds as a short duration: `4.2 s`, `1 min 5 s`.
fn seconds(value: f64) -> String {
    if value < 60. {
        format!("{value:.1} s")
    } else {
        let whole = value.round() as i64;
        format!("{} min {} s", whole / 60, whole % 60)
    }
}

/// Blunders per hundred moves.
fn blunder_rate(entry: &Blunders) -> Option<f64> {
    (entry.moves > 0).then(|| 100. * entry.blunders as f64 / entry.moves as f64)
}

/// Time use: the clock against the opponent's, blunders short of time, and time by phase;
/// `theirs` for a downloaded player's.
fn time_use(time: Option<&TimeUseReport>, theirs: bool, palette: &Palette) -> Option<AnyElement> {
    let time = time?;
    let games = time.games as f64;
    let clock_at = time.clock_at.iter().map(|entry| {
        figure(
            &format!("Clock at move {}", entry.at_move),
            format!("{}% left", entry.player.round()),
            Some(format!("Opponent {}%", entry.opponent.round())),
            palette,
        )
    });
    let blunders = time.blunders.as_ref().and_then(|blunders| {
        let short = blunder_rate(&blunders.short);
        let spare = blunder_rate(&blunders.spare);
        let (value, sub) = match (short, spare) {
            (Some(short), spare) => (
                format!("{short:.1}"),
                spare.map(|spare| format!("{spare:.1} with time to spare")),
            ),
            (None, Some(spare)) => ("–".into(), Some(format!("{spare:.1} with time to spare"))),
            (None, None) => return None,
        };
        Some(figure(
            "Blunders per 100 moves short of time",
            value,
            sub,
            palette,
        ))
    });
    let phases = time.phases.iter().map(|entry| {
        let name = match entry.phase {
            Phase::Opening => "Opening",
            Phase::Middlegame => "Middlegame",
            Phase::Endgame => "Endgame",
        };
        let mut detail = format!("{} a move", seconds(entry.seconds));
        if let Some(share) = entry.share {
            let whose = if theirs { "their" } else { "your" };
            detail.push_str(&format!(" · {}% of {whose} time", share.round()));
        }
        h_flex()
            .justify_between()
            .gap(px(12.))
            .py(px(4.))
            .text_size(px(13.))
            .child(div().child(name))
            .child(
                div()
                    .text_color(palette.text_muted)
                    .font_features(widgets::tabular())
                    .child(detail),
            )
    });
    Some(
        widgets::card(palette)
            .id("insights-time-use")
            .test_support()
            .gap(px(8.))
            .child(widgets::heading("Time use", palette))
            .child(widgets::hint(
                widgets::format_counted(games, "game with clocks", "games with clocks"),
                palette,
            ))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(32.))
                    .py(px(4.))
                    .children(clock_at)
                    .children(blunders),
            )
            .child(v_flex().max_w(px(480.)).children(phases))
            .into_any_element(),
    )
}

fn choices(items: &[(&str, &str)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(value, label)| Choice::new(*value, *label))
        .collect()
}

type Choices = Entity<SelectState<Vec<Choice>>>;

pub struct InsightsPage {
    /// The breakdowns' width at the last layout.
    area: Measured,
    /// The account, or the downloaded player (`PLAYER` and their database's id), reported on.
    account: String,
    /// The accounts and players the choice offers, with their labels.
    offered: Vec<(String, String)>,
    account_select: Choices,
    speed: Choices,
    period: Choices,
    rated: Choices,
    /// Standard chess, or one of the variants the account has played.
    variant: Choices,
    /// The variant keys the select lists now; refilled when a report names others, on the next
    /// frame, where there is a window.
    variant_keys: Vec<String>,
    report: Option<InsightsReport>,
    loading: Loading,
    /// A game sync ran when the accounts last changed: its end brings new games.
    syncing: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for InsightsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl InsightsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> InsightsPage {
        let mut select = |items: Vec<Choice>| {
            let state = cx.new(|cx| SelectState::new(items, None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from("all"), window, cx)
            });
            state
        };
        let speed = select(choices(&SPEEDS));
        let period = select(choices(&PERIODS));
        let rated = select(choices(&RATED));
        let variant = cx.new(|cx| {
            let mut state =
                SelectState::new(vec![Choice::new("standard", "Standard")], None, window, cx);
            state.set_selected_value(&SharedString::from("standard"), window, cx);
            state
        });
        let account_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let accounts = accounts::handle(cx);
        let mut subscriptions: Vec<Subscription> = [&speed, &period, &rated, &variant]
            .into_iter()
            .map(|select| {
                cx.subscribe(select, |this, _, _: &SelectEvent<Vec<Choice>>, cx| {
                    this.load(cx)
                })
            })
            .collect();
        subscriptions.push(cx.subscribe(
            &account_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(account)) = event {
                    this.account = account.to_string();
                    this.load(cx);
                }
            },
        ));
        subscriptions.push(
            cx.observe_in(&accounts, window, |this, accounts, window, cx| {
                // A sync's end brings the games a report read before it lacked: the page opened
                // while a new account's first sync ran showed no games until a filter changed.
                let syncing = accounts.read(cx).syncing();
                let ended = std::mem::replace(&mut this.syncing, syncing) && !syncing;
                this.sync_accounts(window, cx);
                if ended {
                    this.load(cx);
                }
            }),
        );
        // A player's games downloaded, or their database deleted, changes what can be chosen.
        let databases = cx.global::<GameDbHandle>().0.clone();
        subscriptions.push(cx.observe_in(&databases, window, |this, _, window, cx| {
            this.sync_accounts(window, cx)
        }));
        let mut page = InsightsPage {
            area: Measured::default(),
            account: String::new(),
            offered: Vec::new(),
            account_select,
            speed,
            period,
            rated,
            variant,
            variant_keys: vec!["standard".into()],
            report: None,
            loading: Loading::default(),
            syncing: accounts.read(cx).syncing(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.sync_accounts(window, cx);
        page
    }

    /// What a report can be of: the accounts with synced games, Lichess players, then Chess.com
    /// ones (`name@chess.com`), then the players whose games were downloaded (`db:` and their
    /// database's id), each with its label.
    fn sources(cx: &App) -> Vec<(String, String)> {
        let accounts = accounts::handle(cx).read(cx);
        let players = cx
            .global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .filter(|database| database.player.is_some())
            .map(|database| (format!("{PLAYER}{}", database.id), database.name.clone()))
            .collect::<Vec<_>>();
        accounts
            .with_chesscom()
            .into_iter()
            .map(|name| {
                let label = accounts::account_label(&name);
                (name, label)
            })
            .chain(players)
            .collect()
    }

    /// The player's database the report is of, when it is of a downloaded player's games.
    fn player_database(&self) -> Option<&str> {
        self.account.strip_prefix(PLAYER)
    }

    /// The accounts and players offered; the active account first time, or the first.
    fn sync_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sources = Self::sources(cx);
        // The databases change with every import's progress: the choice only when they add or
        // remove a player.
        if sources == self.offered {
            return;
        }
        let items: Vec<Choice> = sources
            .iter()
            .map(|(value, label)| Choice::new(value.clone(), label.clone()))
            .collect();
        self.account_select
            .update(cx, |select, cx| select.set_items(items, window, cx));
        let names: Vec<String> = sources.iter().map(|(value, _)| value.clone()).collect();
        self.offered = sources;
        if !names.contains(&self.account) {
            self.account = accounts::handle(cx)
                .read(cx)
                .active(cx)
                .or_else(|| names.first().cloned())
                .unwrap_or_default();
            let chosen = SharedString::from(self.account.clone());
            self.account_select.update(cx, |select, cx| {
                select.set_selected_value(&chosen, window, cx)
            });
            self.load(cx);
        }
        cx.notify();
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map_or("all".into(), |value| value.to_string())
    }

    /// `InsightsQuery`: unset filters are left out.
    #[doc(hidden)]
    pub fn query(&self, cx: &App) -> InsightsQuery {
        self.filters(cx).of(&self.account)
    }

    /// The filters chosen; unset ones are left out.
    fn filters(&self, cx: &App) -> InsightsFilters {
        let speed = Self::chosen(&self.speed, cx);
        InsightsFilters {
            speed: Speed::ALL
                .iter()
                .copied()
                .find(|choice| choice.as_str() == speed),
            rated: match Self::chosen(&self.rated, cx).as_str() {
                "rated" => Some(true),
                "casual" => Some(false),
                _ => None,
            },
            days: Self::chosen(&self.period, cx).parse().ok(),
            variant: Variant::from_key(&Self::chosen(&self.variant, cx))
                .filter(|variant| !variant.is_standard()),
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        // A variant chosen from elsewhere joins the select now; the report's, once it comes.
        kchess_ui::with_window(cx, Self::sync_variants);
        if self.account.is_empty() {
            // A report still on its way for the previous account must not land once there is none.
            self.loading.stop();
            self.report = None;
            cx.notify();
            return;
        }
        let core = cx.global::<AppCore>();
        let call = match self.player_database() {
            Some(database) => core
                .request(calls::GameDbInsights {
                    database: DatabaseId(database.to_string()),
                    filters: self.filters(cx),
                })
                .boxed_local(),
            None => core
                .request(calls::Insights {
                    query: self.query(cx),
                })
                .boxed_local(),
        };
        self.loading.load(
            cx,
            "insights",
            |this: &mut Self| &mut this.loading,
            call,
            |this, answer, cx| {
                if let Ok(report) = answer {
                    this.report = Some(report);
                    kchess_ui::with_window(cx, Self::sync_variants);
                }
            },
        );
        cx.notify();
    }

    /// Standard, the variants the report names and the one chosen, refilled into the select when
    /// they changed: when a report comes or another is asked for.
    fn sync_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = Self::chosen(&self.variant, cx);
        let mut keys = vec!["standard".to_string()];
        for key in self
            .report
            .iter()
            .flat_map(|report| &report.variants)
            .map(|variant| variant.as_str().to_string())
            .chain((chosen != "standard" && chosen != "all").then_some(chosen.clone()))
        {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if keys == self.variant_keys {
            return;
        }
        let items: Vec<Choice> = keys
            .iter()
            .map(|key| Choice::new(key.clone(), variant_label(key)))
            .collect();
        self.variant.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&SharedString::from(chosen), window, cx);
        });
        self.variant_keys = keys;
    }

    /// A report has come in and none is loading.
    #[cfg(any(test, feature = "test-support"))]
    pub fn loaded(&self) -> bool {
        self.report.is_some() && !self.loading.busy()
    }

    /// A report is in and nothing will replace it on its own: none is loading, and no sync is
    /// running whose end reads it again. A test changes the report shown only then.
    #[cfg(any(test, feature = "test-support"))]
    pub fn settled(&self) -> bool {
        self.loaded() && !self.syncing
    }

    /// How many reports the page has asked for.
    #[cfg(any(test, feature = "test-support"))]
    pub fn requests(&self) -> kchess_ui_app::loading::Turn {
        self.loading.current()
    }

    /// Why the last report failed, if it did.
    #[cfg(any(test, feature = "test-support"))]
    pub fn error(&self) -> Option<&str> {
        self.loading.error().map(|error| error.as_ref())
    }

    /// How many games the last report counted.
    #[cfg(any(test, feature = "test-support"))]
    pub fn report_total(&self) -> Option<f64> {
        self.report.as_ref().map(|report| report.total as f64)
    }

    /// The last report.
    #[cfg(any(test, feature = "test-support"))]
    pub fn report(&self) -> Option<&InsightsReport> {
        self.report.as_ref()
    }

    /// As if the last report had named `variants` as played.
    #[cfg(any(test, feature = "test-support"))]
    pub fn show_report_variants(&mut self, variants: &[&str], cx: &mut Context<Self>) {
        assert!(
            self.settled(),
            "a report on its way, or a sync's end, would replace these variants"
        );
        if let Some(report) = &mut self.report {
            report.variants = variants
                .iter()
                .filter_map(|key| Variant::from_key(key))
                .collect();
        }
        kchess_ui::with_window(cx, Self::sync_variants);
        cx.notify();
    }

    /// As if the last report had had `time` as its time use.
    #[cfg(any(test, feature = "test-support"))]
    pub fn show_time_use(&mut self, time: TimeUseReport, cx: &mut Context<Self>) {
        assert!(
            self.settled(),
            "a report on its way, or a sync's end, would replace this time use"
        );
        if let Some(report) = &mut self.report {
            report.time_use = Some(time);
        }
        cx.notify();
    }

    /// Choose a variant as the select does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn choose_variant(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let key = SharedString::from(key.to_string());
        self.variant
            .update(cx, |select, cx| select.set_selected_value(&key, window, cx));
    }

    /// The page was shown: games may have been synced since.
    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        if self.report.is_some() {
            self.load(cx);
        }
    }
}

/// A headline figure: its name, value and a line under it.
fn figure(label: &str, value: String, sub: Option<String>, palette: &Palette) -> Div {
    // The figures share their card's width rather than bunching at its left.
    widgets::stat_tile(
        label.to_string(),
        value,
        sub.map(IntoElement::into_any_element),
        widgets::StatSize::Figure,
        palette,
    )
    .flex_1()
    .min_w(px(140.))
}

fn headline(report: &InsightsReport, palette: &Palette) -> Div {
    let total = report.total as f64;
    let (win, draw, loss) = record(&report.record);
    let score = if total > 0. {
        (100. * (win + draw / 2.) / total).round()
    } else {
        0.
    };
    let current = report.streaks.current;
    let now = if current > 0 {
        format!(
            "{} in a row now",
            widgets::format_counted(current as f64, "win", "wins")
        )
    } else if current < 0 {
        format!(
            "{} {} in a row now",
            -current,
            if current == -1 { "loss" } else { "losses" }
        )
    } else {
        "No streak now".into()
    };
    let accuracy = report.accuracy.as_ref().map(|accuracy| {
        let games = accuracy.games as f64;
        let mut sub = format!(
            "{} reviewed {}",
            widgets::format_count(games),
            if games == 1. { "game" } else { "games" }
        );
        if let Some(acpl) = accuracy.acpl {
            sub.push_str(&format!(" · ACPL {}", acpl.round()));
        }
        let average = accuracy
            .average
            .map_or("–".into(), |average| format!("{average:.1}%"));
        (average, sub)
    });
    // In a card as every page's content is: drawn bare on the page, the figures and the
    // breakdowns under them looked like another app's.
    widgets::card(palette).child(
        h_flex()
            .flex_wrap()
            .items_start()
            .gap(px(32.))
            .child(figure(
                "Games",
                widgets::format_count(total),
                Some(format!(
                    "{} won · {} drawn · {} lost",
                    widgets::format_count(win),
                    widgets::format_count(draw),
                    widgets::format_count(loss)
                )),
                palette,
            ))
            .child(figure("Score", format!("{score}%"), None, palette))
            .child(figure(
                "Streaks",
                format!(
                    "{} / {}",
                    report.streaks.longest_win, report.streaks.longest_loss
                ),
                Some(now),
                palette,
            ))
            .children(
                accuracy.map(|(average, sub)| figure("Accuracy", average, Some(sub), palette)),
            ),
    )
}

/// `.insight-sections { columns: 3 300px }`: sections kept whole and in order, split into as many
/// columns as fit (at most three) at the least height that holds them, as CSS balances columns.
fn balance(heights: &[f32], columns: usize) -> Vec<usize> {
    let fits = |limit: f32| {
        let mut used = 1;
        let mut height = 0.;
        let mut starts = vec![0];
        for (index, section) in heights.iter().enumerate() {
            if height > 0. && height + section > limit {
                used += 1;
                height = 0.;
                starts.push(index);
            }
            height += section;
        }
        (used <= columns).then_some(starts)
    };
    let mut limits: Vec<f32> = (0..heights.len())
        .flat_map(|start| {
            (start + 1..=heights.len()).map(move |end| heights[start..end].iter().sum())
        })
        .collect();
    limits.sort_by(f32::total_cmp);
    limits.into_iter().find_map(fits).unwrap_or_else(|| vec![0])
}

/// A breakdown's entries: each label with its wins, draws and losses.
type Rows = Vec<(String, (f64, f64, f64))>;

/// A breakdown's entries as result rows.
fn result_rows(rows: Rows, palette: &Palette) -> Vec<AnyElement> {
    rows.into_iter()
        .map(|(label, record)| widgets::result_row(label, None, record, palette).into_any_element())
        .collect()
}

/// One breakdown: its title and its rows.
/// How many columns of cards fit `width`: one per 300 px and its gap, up to three.
fn columns(width: Pixels) -> usize {
    ((f32::from(width) + 16.) / 316.).floor().clamp(1., 3.) as usize
}

fn section(title: &'static str, rows: Vec<AnyElement>, palette: &Palette) -> Div {
    widgets::card(palette)
        .w_full()
        .gap(px(8.))
        .child(div().mb(px(4.)).child(widgets::heading(title, palette)))
        .children(rows)
}

/// A result row that opens something: a button named `label`.
fn opening_row(
    id: impl Into<ElementId>,
    label: String,
    row: impl IntoElement,
    palette: &Palette,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .px(px(6.))
        .mx(px(-6.))
        .rounded(theme::radii::BOX)
        .cursor_pointer()
        .pressable(palette)
        .child(row)
        .on_click(move |_, window, cx| open(window, cx))
        .into_any_element()
}

/// The pawn structures the player had and played against, each a result row that opens its
/// games on the Database page in `own`: Your games, when there is one, or the downloaded
/// player's database (`theirs`).
fn structure_parts(
    structures: Option<&StructureReport>,
    own: Option<&str>,
    player: &str,
    theirs: bool,
    palette: &Palette,
) -> Vec<(&'static str, Vec<AnyElement>)> {
    let Some(structures) = structures else {
        return Vec::new();
    };
    let rows = |lines: &[StructureRecord], id: &'static str| -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let name = line.structure.label();
                let row =
                    widgets::result_row(name.to_string(), None, record(&line.record), palette);
                let Some(own) = own else {
                    return div().child(row).into_any_element();
                };
                let (own, player, structure) =
                    (own.to_string(), player.to_string(), line.structure);
                opening_row(
                    (id, index),
                    name.to_string(),
                    row,
                    palette,
                    move |window, cx| {
                        let link = Link::GamesWithStructure {
                            database: own.clone(),
                            player: player.clone(),
                            structure,
                        };
                        follow(link, window, cx)
                    },
                )
            })
            .collect()
    };
    // A downloaded player's are theirs, and their opponents' the others.
    let (mine, others) = if theirs {
        ("Their pawn structures", "Opponents' pawn structures")
    } else {
        ("Your pawn structures", "Their pawn structures")
    };
    [
        (mine, rows(&structures.yours, "insights-structure-yours")),
        (
            others,
            rows(&structures.theirs, "insights-structure-theirs"),
        ),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

/// The tactics behind the player's mistakes and blunders, each kind a result row of the games
/// it was in, which opens that kind's positions in Your mistakes (from `query`'s games; a
/// downloaded player's, with none, are no positions of yours to practise).
fn tactic_parts(
    tactics: Option<&TacticsReport>,
    query: Option<&InsightsQuery>,
    palette: &Palette,
) -> Vec<(&'static str, Vec<AnyElement>)> {
    let Some(tactics) = tactics.filter(|tactics| !tactics.kinds.is_empty()) else {
        return Vec::new();
    };
    let rows = tactics
        .kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            let label = kind.tactic.label();
            let times = match kind.moves {
                1 => "once".to_string(),
                moves => format!("{moves} times"),
            };
            let row = widgets::result_row(
                label.to_string(),
                Some(times.clone()),
                record(&kind.record),
                palette,
            );
            let Some(query) = query else {
                return div().child(row).into_any_element();
            };
            let (query, tactic) = (query.clone(), kind.tactic);
            opening_row(
                ("insights-tactic", index),
                format!("{label}: {times}"),
                row,
                palette,
                move |window, cx| {
                    let query = query.clone();
                    follow(Link::PractiseTactic { query, tactic }, window, cx)
                },
            )
        })
        .collect();
    vec![("Tactics you miss", rows)]
}

/// The endgames the tablebases decide, won ones and drawn ones, each kind of endgame a result
/// row; one whose win or draw a move of yours let go opens those positions in Your endgames
/// (a downloaded player's, `theirs`, are no positions of yours to practise). Without the
/// tablebases, the way to them.
fn endgame_parts(
    endgames: Option<&EndgameReport>,
    theirs: bool,
    palette: &Palette,
) -> Vec<(&'static str, Vec<AnyElement>)> {
    let Some(endgames) = endgames else {
        return Vec::new();
    };
    if !endgames.tables {
        let get = Button::new("insights-endgame-tablebases")
            .small()
            .outline()
            .label("Get the tablebases")
            .on_click(|_, window, cx| {
                kchess_ui_nav::shell::open_settings(
                    kchess_ui_nav::sections::Section::Storage,
                    window,
                    cx,
                )
            });
        return vec![("Endgames", vec![h_flex().child(get).into_any_element()])];
    }
    let rows = |lines: &[EndgameRecord], id: &'static str| -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let let_go = line.let_go.len();
                let row = widgets::result_row(
                    line.material.clone(),
                    (let_go > 0).then(|| format!("{let_go} let go")),
                    record(&line.record),
                    palette,
                );
                if let_go == 0 || theirs {
                    return div().child(row).into_any_element();
                }
                let positions = line.let_go.clone();
                opening_row(
                    (id, index),
                    format!("{}: {let_go} let go", line.material),
                    row,
                    palette,
                    move |window, cx| follow(Link::YourEndgames(positions.clone()), window, cx),
                )
            })
            .collect()
    };
    [
        ("Won endgames", rows(&endgames.won, "insights-endgame-won")),
        (
            "Drawn endgames",
            rows(&endgames.drawn, "insights-endgame-drawn"),
        ),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

/// No saved online games: ways to get some.
fn no_games(palette: &Palette) -> AnyElement {
    widgets::card(palette)
        .child(
            widgets::empty_state(
                icon("chart-pie"),
                "No saved online games to explore",
                None,
                palette,
            )
            .child(
                h_flex()
                    .justify_center()
                    .gap(px(8.))
                    .mt(px(8.))
                    .child(
                        Button::new("insights-follow")
                            .primary()
                            .icon(icon("user-plus"))
                            .label("Follow a player")
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Friends, window, cx)
                            }),
                    )
                    .child(
                        Button::new("insights-analyse")
                            .outline()
                            .label("Analyse a PGN")
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Analysis, window, cx)
                            }),
                    ),
            ),
        )
        .into_any_element()
}

/// No finished games match the filters: where to sync more.
fn no_match(palette: &Palette) -> AnyElement {
    widgets::card(palette)
        .child(
            widgets::empty_state(
                icon("chart-pie"),
                "No finished games match",
                Some("Sync games from History, or widen the filters".into()),
                palette,
            )
            .child(
                h_flex().justify_center().mt(px(8.)).child(
                    Button::new("insights-history")
                        .outline()
                        .label("Open history")
                        .on_click(|_, window, cx| follow(Link::LichessGames, window, cx)),
                ),
            ),
        )
        .into_any_element()
}

/// The results broken down by colour, speed, rating, length, clock, day, hour and ending.
fn result_parts(report: &InsightsReport) -> Vec<(&'static str, Rows)> {
    let bands = |bands: &[kchess_contracts::types::BandRecord]| -> Rows {
        bands
            .iter()
            .map(|band| (band.label.clone(), record(&band.record)))
            .collect()
    };
    vec![
        (
            "By colour",
            vec![
                ("White".into(), record(&report.by_color.white)),
                ("Black".into(), record(&report.by_color.black)),
            ],
        ),
        (
            "By speed",
            report
                .by_speed
                .iter()
                .map(|entry| {
                    let name = entry.speed.label();
                    (name.to_string(), record(&entry.record))
                })
                .collect(),
        ),
        ("By opponent rating", bands(&report.by_opponent)),
        ("By game length", bands(&report.by_length)),
        ("By clock", by_clock(report.time_use.as_ref())),
        (
            "By day",
            report
                .by_weekday
                .iter()
                .enumerate()
                .map(|(day, entry)| (WEEKDAYS[day % 7].to_string(), record(entry)))
                .collect(),
        ),
        ("By time of day", by_time(&report.by_hour)),
        (
            "How games ended",
            report
                .endings
                .iter()
                .map(|entry| {
                    (
                        kchess_domain::records::games::status_label(&entry.status).to_string(),
                        record(&entry.record),
                    )
                })
                .collect(),
        ),
    ]
}

/// The openings played, with the best and weakest.
fn openings_card(
    openings: &[OpeningRecord],
    best: Option<(String, String)>,
    palette: &Palette,
) -> Div {
    widgets::card(palette)
        .gap(px(8.))
        .child(widgets::heading("Openings", palette))
        .children(best.map(|(top, bottom)| {
            widgets::hint(
                format!("Best: {top} · weakest: {bottom} (at least 5 games)"),
                palette,
            )
        }))
        .when(openings.is_empty(), |list| {
            list.child(widgets::hint(
                "No opening has two synced games yet",
                palette,
            ))
        })
        .child(
            h_flex()
                .flex_wrap()
                .gap_x(px(40.))
                .children(openings.iter().map(|entry| {
                    div().flex_1().min_w(px(360.)).child(widgets::result_row(
                        entry.name.clone(),
                        Some(format!("{} as White", entry.as_white)),
                        record(&entry.record),
                        palette,
                    ))
                })),
        )
}

impl Render for InsightsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let offered = self.offered.len();
        let filters = self.render_filters(offered);
        let report = self.report.clone();
        let total = report.as_ref().map_or(0., |report| report.total as f64);
        // The filters keep the top line, over the headline: beside it, they went under it once
        // it loaded wide, and back up when a filter matched nothing, under the pointer that chose
        // it. Filters wait for games to filter.
        let header = v_flex()
            .gap(px(16.))
            .when(offered > 0, |header| header.child(filters))
            .children(
                report
                    .as_ref()
                    .filter(|_| total > 0. && self.loading.error().is_none())
                    .map(|report| headline(report, &palette)),
            );
        let body: AnyElement = if offered == 0 {
            no_games(&palette)
        } else if let Some(error) = self.loading.error().cloned() {
            widgets::card(&palette)
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(palette.error)
                        .child(error),
                )
                .child(
                    h_flex().child(
                        widgets::try_again("insights-retry")
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    ),
                )
                .into_any_element()
        } else if self.loading.busy() && report.is_none() {
            widgets::loading_cards(
                "insights-loading",
                "Loading insights…",
                columns(self.area.size_in(window).width),
                &palette,
            )
            .into_any_element()
        } else if report.is_some() && total <= 0. && self.player_database().is_some() {
            // A downloaded player's games come from the Database page, not History.
            widgets::card(&palette)
                .child(widgets::empty_state(
                    icon("chart-pie"),
                    "No finished games match",
                    None,
                    &palette,
                ))
                .into_any_element()
        } else if report.is_some() && total <= 0. {
            no_match(&palette)
        } else if let Some(report) = self.report.clone() {
            // A structure's games open in Your games, or in the downloaded player's database.
            let own = match self.player_database() {
                Some(database) => Some(database.to_string()),
                None => cx
                    .global::<GameDbHandle>()
                    .0
                    .read(cx)
                    .databases(cx)
                    .iter()
                    .find(|database| database.source == DatabaseSource::Own)
                    .map(|database| database.id.clone()),
            };
            let query = self.query(cx);
            self.breakdowns(
                &report,
                &query,
                own.as_deref(),
                self.area.size_in(window).width,
                &palette,
            )
            .into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("insights-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(px(16.))
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header)
                    // Measured for the breakdowns' column count (`columns: 3 300px`).
                    .child(div().relative().child(self.area.probe(cx)).child(body)),
            )
    }
}

impl InsightsPage {
    /// The account, speed, period, rated and variant filters.
    fn render_filters(&self, offered: usize) -> Div {
        h_flex()
            .gap(px(8.))
            .flex_wrap()
            .when(offered > 1, |row| {
                row.child(
                    div()
                        .w(px(180.))
                        .child(Select::new(&self.account_select).accessibility_label("Account")),
                )
            })
            .child(
                div()
                    .w(px(170.))
                    .child(Select::new(&self.speed).accessibility_label("Speed")),
            )
            .child(
                div()
                    .w(px(150.))
                    .child(Select::new(&self.period).accessibility_label("Period")),
            )
            .child(
                div()
                    .w(px(170.))
                    .child(Select::new(&self.rated).accessibility_label("Rated or casual")),
            )
            // Only for an account with variant games.
            .when(self.variant_keys.len() > 1, |row| {
                row.child(
                    div()
                        .w(px(160.))
                        .child(Select::new(&self.variant).accessibility_label("Variant")),
                )
            })
    }

    /// The report's breakdowns; `own` is Your games, where a pawn structure's games open.
    fn breakdowns(
        &self,
        report: &InsightsReport,
        query: &InsightsQuery,
        own: Option<&str>,
        width: Pixels,
        palette: &Palette,
    ) -> Div {
        // A downloaded player's report is theirs, not yours.
        let theirs = self.player_database().is_some();
        let parts = result_parts(report);
        // Without clocked games there is nothing to break down by clock.
        let parts: Vec<(&'static str, Vec<AnyElement>)> = parts
            .into_iter()
            .filter(|(title, rows)| *title != "By clock" || !rows.is_empty())
            .map(|(title, rows)| (title, result_rows(rows, palette)))
            .chain(tactic_parts(
                report.tactics.as_ref(),
                (!theirs).then_some(query),
                palette,
            ))
            .chain(endgame_parts(report.endgames.as_ref(), theirs, palette))
            .chain(structure_parts(
                report.structures.as_ref(),
                own,
                kchess_domain::chesscom::username_of(&report.account).unwrap_or(&report.account),
                theirs,
                palette,
            ))
            .collect();
        let openings = &report.by_opening;
        let best = best_and_weakest(openings);
        // Each section's height for balancing: its title and a row per entry.
        let heights: Vec<f32> = parts
            .iter()
            .map(|(_, rows)| 70. + rows.len() as f32 * 34. + 16.)
            .collect();
        let columns = columns(width);
        let mut starts = balance(&heights, columns);
        starts.push(parts.len());
        let mut parts = parts.into_iter();
        let column_list: Vec<Div> = starts
            .windows(2)
            .map(|range| {
                v_flex().flex_1().min_w_0().gap(px(16.)).children(
                    parts
                        .by_ref()
                        .take(range[1] - range[0])
                        .map(|(title, rows)| section(title, rows, palette)),
                )
            })
            .collect();
        v_flex()
            .gap(px(16.))
            .child(h_flex().items_start().gap(px(16.)).children(column_list))
            .children(time_use(report.time_use.as_ref(), theirs, palette))
            .child(openings_card(openings, best, palette))
    }
}

impl PageView for InsightsPage {
    const INFO: PageInfo = PageInfo {
        page: Page::Insights,
        label: "Insights",
        short: "Insights",
        icon: "chart-pie",
        group: Some(NavGroup::Lichess),
        keywords: "stats openings performance",
    };

    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        InsightsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |insights, cx| insights.shown(cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        InsightsPage, Link, balance, best_and_weakest, blunder_rate, by_clock, by_time, seconds,
    };
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{AppContext as _, Entity, WindowHandle};
    use kchess_contracts::calls;
    use kchess_contracts::types::{
        Account, AppData, DatabaseInfo, DatabaseSource, EndgameRecord, EndgameReport, GameDbStatus,
        GameDbStructure, InsightsReport, MissedTactic, ProfileArea, StructureRecord,
        StructureReport, TacticRecord, TacticsReport,
    };
    use kchess_ui_app::scripted::Script;
    use kchess_ui_board::testing::Started;
    use kchess_ui_nav::testing::OnlyPage;
    use std::rc::Rc;

    /// The page in a window of its own, tall enough to show every breakdown, in a shell holding
    /// only it, over a scripted core whose one account, alice, has `report` as her games' report,
    /// and whose own games are the database `own`.
    fn open(
        cx: &mut gpui_kit::TestAppContext,
        report: InsightsReport,
    ) -> (
        Started,
        Script,
        WindowHandle<InsightsPage>,
        Entity<InsightsPage>,
        Rc<OnlyPage>,
    ) {
        let (mut app, script) = Started::scripted(cx);
        let settings = kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core;
        script
            .answer::<calls::LoadData>(AppData {
                settings,
                accounts: vec![Account {
                    username: "alice".into(),
                    connected: true,
                    last_synced_at: None,
                    synced_play_time: None,
                    game_alerts: true,
                }],
                game_count: 0,
            })
            .answer::<calls::GameDbStatus>(GameDbStatus {
                databases: vec![DatabaseInfo {
                    id: "own".into(),
                    name: "Your games".into(),
                    source: DatabaseSource::Own,
                    games: 1,
                    bytes: 0,
                    updated_at: 0,
                    index_depth: 0,
                    attribution: None,
                    player: None,
                    lichess_rating: None,
                }],
                busy: false,
            })
            .answer::<calls::Insights>(report);
        app.with_window(|_, cx| {
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
            script.changed_elsewhere(cx, vec![ProfileArea::GameDb]);
        });
        app.cx().run_until_parked();
        let (window, page) = app.with_window(|_, cx| {
            let bounds = gpui_kit::Bounds::centered(
                None,
                gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.)),
                cx,
            );
            let options = gpui_kit::WindowOptions {
                window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            let window = cx
                .open_window(options, |window, cx| {
                    cx.new(|cx| InsightsPage::new(window, cx))
                })
                .expect("a window");
            let page = window.update(cx, |_, _, cx| cx.entity()).expect("the page");
            (window, page)
        });
        let shell = Rc::new(OnlyPage::of(page.clone()));
        app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
        app.cx().run_until_parked();
        (app, script, window, page, shell)
    }

    fn drawn<R>(
        app: &mut Started,
        window: WindowHandle<InsightsPage>,
        read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
    ) -> R {
        app.cx().run_until_parked();
        app.cx()
            .update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    fn click(
        app: &mut Started,
        window: WindowHandle<InsightsPage>,
        id: impl Into<gpui_kit::ElementId>,
    ) {
        let id = id.into();
        drawn(app, window, |window, cx| window.click(id, cx));
        app.cx().run_until_parked();
    }

    /// A report with a game of every kind the breakdowns open: a tactic missed, an endgame win
    /// let go and a pawn structure.
    fn report() -> InsightsReport {
        let one = games(1, 0, 0);
        InsightsReport {
            account: "alice".into(),
            total: 1,
            record: one,
            tactics: Some(TacticsReport {
                games: 1,
                kinds: vec![TacticRecord {
                    tactic: MissedTactic::MissedFork,
                    moves: 1,
                    record: one,
                }],
            }),
            endgames: Some(EndgameReport {
                tables: true,
                games: 1,
                won: vec![EndgameRecord {
                    material: "KR vs K".into(),
                    record: one,
                    let_go: vec!["8/8/8/8/8/8/8/KR5k w - - 0 1".into()],
                }],
                drawn: Vec::new(),
            }),
            structures: Some(StructureReport {
                games: 1,
                yours: vec![StructureRecord {
                    structure: GameDbStructure::Carlsbad,
                    record: one,
                }],
                theirs: Vec::new(),
            }),
            ..Default::default()
        }
    }

    /// Each breakdown that opens something follows a link to the page that shows it, without
    /// naming that page's crate: a tactic to Your mistakes, an endgame let go to Your endgames, a
    /// pawn structure to its games in Your games.
    #[gpui_kit::test]
    fn the_breakdowns_open_their_positions_and_games_on_other_pages(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script, window, page, shell) = open(cx, report());
        assert!(app.with_window(|_, cx| page.read(cx).settled()));
        assert_eq!(script.calls::<calls::Insights>().len(), 1);
        let shown = drawn(&mut app, window, |window, _| {
            (
                window.try_find_by_label("Forks missed: once").is_some(),
                window.try_find_by_label("KR vs K: 1 let go").is_some(),
                window.try_find_by_label("Carlsbad").is_some(),
            )
        });
        assert_eq!(shown, (true, true, true));
        // Time use shows once games have clocks.
        let time_use = |app: &mut Started| {
            drawn(app, window, |window, _| {
                window
                    .try_find(gpui_kit::ElementId::from("insights-time-use"))
                    .is_some()
            })
        };
        assert!(!time_use(&mut app));
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.show_time_use(
                    kchess_contracts::types::TimeUseReport {
                        games: 1,
                        trouble: games(0, 0, 1),
                        spare: games(1, 0, 0),
                        clock_at: vec![kchess_contracts::types::ClockAt {
                            at_move: 20,
                            games: 1,
                            player: 41.6,
                            opponent: 55.,
                        }],
                        blunders: Some(kchess_contracts::types::BlundersByTime {
                            games: 1,
                            short: Blunders {
                                moves: 40,
                                blunders: 3,
                            },
                            spare: Blunders {
                                moves: 200,
                                blunders: 2,
                            },
                        }),
                        ..Default::default()
                    },
                    cx,
                )
            })
        });
        assert!(time_use(&mut app));
        click(&mut app, window, ("insights-tactic", 0usize));
        click(&mut app, window, ("insights-endgame-won", 0usize));
        click(&mut app, window, ("insights-structure-yours", 0usize));
        let opened = shell.opened.borrow().clone();
        let query = app.with_window(|_, cx| page.read(cx).query(cx));
        assert_eq!(
            opened,
            [
                format!(
                    "Practice:{:?}",
                    Link::PractiseTactic {
                        query,
                        tactic: MissedTactic::MissedFork
                    }
                ),
                format!(
                    "Practice:{:?}",
                    Link::YourEndgames(vec!["8/8/8/8/8/8/8/KR5k w - - 0 1".into()])
                ),
                format!(
                    "Database:{:?}",
                    Link::GamesWithStructure {
                        database: "own".into(),
                        player: "alice".into(),
                        structure: GameDbStructure::Carlsbad,
                    }
                ),
            ]
        );
    }

    /// No game matches the filters: History, where more are synced, is a link away.
    #[gpui_kit::test]
    fn no_match_leads_to_history(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, window, _page, shell) = open(cx, InsightsReport::default());
        click(&mut app, window, "insights-history");
        assert_eq!(*shell.opened.borrow(), ["History:LichessGames"]);
    }

    /// The Variant choice shows only once the report names a variant played, and choosing one
    /// filters the report to that variant's games alone.
    #[gpui_kit::test]
    fn a_variant_is_offered_once_played_and_filters_when_chosen(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, window, page, _shell) = open(cx, report());
        let offered = |app: &mut Started| {
            drawn(app, window, |window, _| {
                window.try_find_by_label("Variant").is_some()
            })
        };
        assert!(!offered(&mut app));
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| page.show_report_variants(&["chess960"], cx))
        });
        app.cx().run_until_parked();
        assert!(offered(&mut app));
        assert_eq!(
            app.with_window(|_, cx| page.read(cx).query(cx)).variant,
            None,
            "standard chess until a variant is chosen"
        );
        app.cx()
            .update_window(window.into(), |_, window, cx| {
                page.update(cx, |page, cx| page.choose_variant("chess960", window, cx))
            })
            .expect("the window");
        app.cx().run_until_parked();
        assert_eq!(
            app.with_window(|_, cx| page.read(cx).query(cx)).variant,
            Some(kchess_domain::variant::Variant::Chess960)
        );
    }

    /// A report that fails shows why, with a way to ask again.
    #[gpui_kit::test]
    fn a_failed_report_shows_why_and_asks_again(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, window, page, _shell) = open(cx, report());
        script.fail::<calls::Insights>("The games could not be read.");
        app.with_window(|_, cx| page.update(cx, |page, cx| page.load(cx)));
        app.cx().run_until_parked();
        assert_eq!(
            app.with_window(|_, cx| page.read(cx).error().map(str::to_string)),
            Some("The games could not be read.".into())
        );
        script.answer::<calls::Insights>(report());
        click(&mut app, window, "insights-retry");
        assert!(app.with_window(|_, cx| page.read(cx).error().is_none()));
        assert_eq!(script.calls::<calls::Insights>().len(), 3);
    }

    /// Signing out while an account's report loaded kept the request current: the report then
    /// landed under no account, and the page kept loading until it did.
    #[gpui_kit::test]
    fn a_report_for_an_account_that_is_gone_does_not_land(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script) = Started::scripted(cx);
        let (loading, stale) = app.with_window(|window, cx| {
            let page = cx.new(|cx| InsightsPage::new(window, cx));
            page.update(cx, |page, cx| {
                page.account = "Alice".into();
                page.load(cx);
                let asked = page.loading.current();
                page.account.clear();
                page.load(cx);
                (page.loading.busy(), page.loading.is_current(asked))
            })
        });
        assert!(!loading && !stale);
    }

    use kchess_contracts::types::{Blunders, GameRecord, OpeningRecord};

    fn games(win: i64, draw: i64, loss: i64) -> GameRecord {
        GameRecord {
            total: win + draw + loss,
            win,
            loss,
            draw,
        }
    }

    /// The columns put colour, speed and opponent rating first; length and day next;
    /// time of day and endings last.
    #[test]
    fn sections_balance_into_columns_as_css_does() {
        let rows = [2., 6., 5., 4., 7., 6., 9.];
        let heights: Vec<f32> = rows.iter().map(|rows| 70. + rows * 34. + 16.).collect();
        assert_eq!(balance(&heights, 3), vec![0, 3, 5]);
        assert_eq!(balance(&heights, 1), vec![0]);
    }

    #[test]
    fn hours_group_into_four_hour_blocks() {
        let mut hours = vec![GameRecord::default(); 24];
        hours[1] = games(2, 1, 0);
        hours[3] = games(1, 0, 4);
        let blocks = by_time(&hours);
        assert_eq!(blocks.len(), 6);
        assert_eq!(blocks[0], ("00:00–04:00".to_string(), (3., 1., 4.)));
        assert_eq!(blocks[5].0, "20:00–24:00");
    }

    #[test]
    fn the_best_and_weakest_need_five_games() {
        let opening = |name: &str, win: i64, total: i64| OpeningRecord {
            name: name.into(),
            record: games(win, 0, total - win),
            as_white: 0,
        };
        let openings = [
            opening("Sicilian", 8, 10),
            opening("French", 1, 6),
            opening("Rare", 3, 3),
        ];
        assert_eq!(
            best_and_weakest(&openings),
            Some(("Sicilian".into(), "French".into()))
        );
        assert_eq!(best_and_weakest(&openings[..1]), None);
    }

    #[test]
    fn clock_figures_read_as_words() {
        assert!(by_clock(None).is_empty());
        let time = kchess_contracts::types::TimeUseReport {
            trouble: games(1, 0, 2),
            ..Default::default()
        };
        assert_eq!(
            by_clock(Some(&time)),
            vec![("Short of time".to_string(), (1., 0., 2.))],
            "a side with no games is left out"
        );
        assert_eq!(seconds(4.25), "4.2 s");
        assert_eq!(seconds(65.), "1 min 5 s");
        let rate = |moves, blunders| blunder_rate(&Blunders { moves, blunders });
        assert_eq!(rate(50, 2), Some(4.));
        assert_eq!(rate(0, 0), None);
    }
}
