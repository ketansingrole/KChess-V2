//! Puzzles → History: every attempt, the ones kept
//! on this computer (with partial credit) and the ones Lichess recorded (only the result), in one
//! list, each to try again or study on the analysis board; with today's and all-time totals.

use crate::loading::Loading;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{ActivityMax, Username};
use kchess_contracts::types::{
    Puzzle, PuzzleActivityEntry, PuzzleAttempt, PuzzleProgress, PuzzleProgressQuery,
    PuzzleWrongMove, Reply,
};
use kchess_ui_app::log::ResultExt as _;

use super::{Theme, ViewPreference, theme_name};
use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::{self, Choice, Look, Pill};
use kchess_ui::icon;
use kchess_ui_nav::play_layout::Measured;

const FILTERS: [(&str, &str); 5] = [
    ("all", "All"),
    ("practice", "Practice"),
    ("offline", "Downloaded"),
    ("rated", "Rated"),
    ("lichess", "Lichess"),
];
/// The width every column of a row takes, with room for its themes.
const COLUMNS_WIDTH: f32 = 96. + 120. + 130. + 56. + 110. + 120. + 6. * 12. + 24. + 160.;
/// Whether a list card this wide (padding included; zero before it is laid out) puts each row
/// on two lines rather than in columns.
fn compact(card: Pixels) -> bool {
    card > px(0.) && card - px(40.) < px(COLUMNS_WIDTH)
}

/// Lichess's record of an attempt also kept here is the same attempt within this window.
const SAME_ATTEMPT_MS: f64 = 15. * 60_000.;

/// What the page does for a row.
pub enum HistoryEvent {
    Retry(Puzzle),
    Analyse(Puzzle, Vec<PuzzleWrongMove>),
    Train,
    Reconnect,
}

impl EventEmitter<HistoryEvent> for PuzzleHistory {}

/// One row: an attempt kept here, or one Lichess recorded.
struct Row {
    at: f64,
    /// The outcome's label and look.
    badge: (&'static str, Look),
    /// Solved, with or without a hint.
    solved: bool,
    moves: Option<String>,
    puzzle: Puzzle,
    wrong: Vec<PuzzleWrongMove>,
    /// The mode shown, and the one the filter matches.
    mode: &'static str,
    played_in: &'static str,
}

fn badge_of(outcome: &str) -> (&'static str, Look) {
    match outcome {
        "solved" => ("Solved", Look::Success),
        "hinted" => ("With hint", Look::Success),
        "partial" => ("Partial", Look::Info),
        "missed" => ("Missed", Look::Error),
        _ => ("Revealed", Look::NeutralSubtle),
    }
}

fn mode_of(mode: &str) -> &'static str {
    match mode {
        "offline" => "offline",
        "rated" => "rated",
        "retry" => "retry",
        "lichess" => "lichess",
        _ => "practice",
    }
}

/// A mode's label, icon and tip.
fn mode_look(mode: &str) -> (&'static str, Icon, &'static str) {
    match mode {
        "offline" => (
            "Downloaded",
            icon("hard-drive"),
            "From the puzzle database on this computer",
        ),
        "rated" => (
            "Rated",
            icon("cloud-upload"),
            "Counted in your Lichess puzzle rating",
        ),
        "retry" => ("Retry", icon("rotate-ccw"), "Tried again: not counted"),
        "lichess" => (
            "Lichess",
            icon("cloud-download"),
            "Recorded by Lichess: only the result is known",
        ),
        _ => ("Practice", icon("dumbbell"), "Lichess puzzle, unrated"),
    }
}

/// Local attempts and Lichess activity, newest first, each attempt once.
fn rows_of(local: &[PuzzleAttempt], lichess: &[PuzzleActivityEntry]) -> Vec<Row> {
    let mut rows: Vec<Row> = local
        .iter()
        .map(|attempt| {
            let wrong = attempt.wrong;
            let moves = format!(
                "{}/{} moves{}",
                attempt.found,
                attempt.total,
                if wrong > 0 {
                    format!(" · {wrong} wrong")
                } else {
                    String::new()
                }
            );
            let mode = mode_of(attempt.mode.as_str());
            let outcome = attempt.outcome.as_str();
            Row {
                at: attempt.at as f64,
                badge: badge_of(outcome),
                solved: matches!(outcome, "solved" | "hinted"),
                moves: Some(moves),
                puzzle: attempt.puzzle.clone(),
                wrong: attempt.wrong_moves.clone().unwrap_or_default(),
                mode: if attempt.retry { "retry" } else { mode },
                played_in: mode,
            }
        })
        .collect();
    for entry in lichess {
        let date = entry.date.unwrap_or_default() as f64;
        let kept = local.iter().any(|attempt| {
            attempt.puzzle.id == entry.puzzle.id
                && (attempt.at as f64 - date).abs() < SAME_ATTEMPT_MS
        });
        if kept {
            continue;
        }
        rows.push(Row {
            at: date,
            badge: if entry.win {
                badge_of("solved")
            } else {
                badge_of("missed")
            },
            solved: entry.win,
            moves: None,
            puzzle: entry.puzzle.clone(),
            wrong: Vec::new(),
            mode: "lichess",
            played_in: "lichess",
        });
    }
    rows.sort_by(|a, b| b.at.total_cmp(&a.at));
    rows
}

/// The time today, "Yesterday" and the time, else the date.
fn played_text(at: f64, now: &jiff::ZonedDateTime) -> String {
    let Some(played) = crate::dates::local(at) else {
        return String::new();
    };
    let today = now.date();
    let time = played.strftime("%-I:%M %p").to_string();
    if played.date() == today {
        time
    } else if today.yesterday().ok() == Some(played.date()) {
        format!("Yesterday {time}")
    } else if played.year() == now.year() {
        played.strftime("%b %-d").to_string()
    } else {
        played.strftime("%b %-d, %Y").to_string()
    }
}

pub struct PuzzleHistory {
    /// `puzzleProgress`: today's and all-time totals and the attempts kept here.
    progress: PuzzleProgress,
    /// The core has answered for the progress once. Until then the page is its loading line:
    /// drawn before it, the list said "No puzzles yet" and the totals pushed it down on arrival.
    progress_known: bool,
    /// The reads of `progress`, one each time the tab shows: the core answers them in any order,
    /// so only the latest counts. A read from before a puzzle was played, arriving last, left it
    /// out of the history.
    progress_reads: crate::loading::Epoch,
    /// `puzzleActivity`: what Lichess recorded for the account.
    activity: Vec<PuzzleActivityEntry>,
    pub(crate) account: String,
    /// `puzzleActivity`'s load.
    loading: Loading,
    reconnect: bool,
    loaded: String,
    themes: Vec<Theme>,
    filter: Entity<SelectState<Vec<Choice>>>,
    /// The list's card, to fit the rows' columns to it.
    area: Measured,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleHistory {
    pub fn new(themes: Vec<Theme>, window: &mut Window, cx: &mut Context<Self>) -> PuzzleHistory {
        let chosen = crate::prefs::get(cx)
            .puzzle_history_filter
            .clone()
            .unwrap_or_else(|| "all".into());
        let filter = cx.new(|cx| {
            SelectState::new(
                FILTERS
                    .iter()
                    .map(|(value, label)| Choice::new(*value, *label))
                    .collect(),
                None,
                window,
                cx,
            )
        });
        filter.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(chosen), window, cx)
        });
        let subscriptions =
            vec![
                cx.subscribe(&filter, |_, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::PuzzleHistoryFilter(Some(value.to_string())),
                        );
                        cx.notify();
                    }
                }),
            ];
        PuzzleHistory {
            progress: PuzzleProgress::default(),
            progress_known: false,
            progress_reads: crate::loading::Epoch::default(),
            activity: Vec::new(),
            account: String::new(),
            loading: Loading::default(),
            reconnect: false,
            loaded: String::new(),
            themes,
            filter,
            area: Measured::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The tab was shown for `account` (the rated account; empty without one).
    pub fn shown(&mut self, account: String, cx: &mut Context<Self>) {
        let today = crate::dates::today("%Y-%m-%d");
        let read = self.progress_reads.start();
        let progress = cx.global::<AppCore>().request(calls::PuzzleProgress {
            query: PuzzleProgressQuery { today, limit: 200 },
        });
        cx.spawn(async move |this, cx| {
            // A failure leaves the totals as they were, logged, and the page shown.
            let progress = progress.await.warn_on_err();
            this.update(cx, |this, cx| {
                if !this.progress_reads.is_current(read) {
                    return;
                }
                if let Some(progress) = progress {
                    this.progress = progress;
                }
                this.progress_known = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
        if account != self.account {
            self.account = account;
            self.activity.clear();
            self.loaded.clear();
        }
        self.load_activity(false, cx);
    }

    /// What Lichess recorded (`force` asks again).
    fn load_activity(&mut self, force: bool, cx: &mut Context<Self>) {
        let who = self.account.clone();
        if who.is_empty() {
            // Activity still on its way for the previous account must not land once there is none.
            self.loading.stop();
            self.reconnect = false;
            return;
        }
        if !force && self.loaded == who {
            return;
        }
        self.reconnect = false;
        let activity = cx.global::<AppCore>().request(calls::PuzzleActivity {
            account: Username(who.clone()),
            max: ActivityMax(100),
        });
        self.loading.load(
            cx,
            "puzzles",
            |this: &mut Self| &mut this.loading,
            activity,
            |this, answer, _| match answer {
                Ok(Reply::NeedsReconnect) => this.reconnect = true,
                Ok(Reply::Done(activity)) => {
                    this.activity = activity;
                    this.loaded = who;
                }
                Err(_) => {}
            },
        );
        cx.notify();
    }

    fn summary(&self, palette: &Palette) -> Option<Div> {
        let (all, today) = (&self.progress.all, &self.progress.today);
        let attempts = Some(all.attempts as f64).filter(|attempts| *attempts > 0.)?;
        let found = all.moves_found as f64;
        let tried = all.moves_tried as f64;
        let accuracy = (tried > 0.).then(|| (found / tried * 100.).round());
        let solved_share = ((all.solved + all.hinted) as f64 / attempts * 100.).round();
        let partial = all.partial as f64;
        let card = |label: &str, value: String, sub: String| {
            widgets::card(palette)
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
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .child(sub),
                )
        };
        Some(
            h_flex()
                .flex_wrap()
                .gap(px(12.))
                .child(card(
                    "Today",
                    widgets::format_count(today.attempts as f64),
                    format!(
                        "{} solved · {}/{} moves",
                        today.solved + today.hinted,
                        today.moves_found,
                        today.moves_tried
                    ),
                ))
                .child(card(
                    "All time",
                    widgets::format_count(attempts),
                    if partial > 0. {
                        format!(
                            "{solved_share}% solved · {} partial",
                            widgets::format_count(partial)
                        )
                    } else {
                        format!("{solved_share}% solved")
                    },
                ))
                .child(card(
                    "Move accuracy",
                    accuracy.map_or_else(|| "—".into(), |accuracy| format!("{accuracy}%")),
                    format!(
                        "{} of {} moves right",
                        widgets::format_count(found),
                        widgets::format_count(tried)
                    ),
                ))
                .child(card(
                    "Days in a row",
                    format!("{}", self.progress.day_streak),
                    format!("Best {}", self.progress.best_day_streak),
                )),
        )
    }
}

impl Render for PuzzleHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let page = div()
            .id("puzzle-history")
            .test_support()
            .size_full()
            .overflow_y_scroll();
        if !self.progress_known {
            return page.child(
                div()
                    .px(kchess_ui_nav::play_layout::side_padding(window))
                    .pt(px(20.))
                    .child(crate::widgets::loading_rows(
                        "puzzles-history-loading",
                        "Loading puzzles…",
                        6,
                        &palette,
                    )),
            );
        }
        let filter = crate::prefs::get(cx)
            .puzzle_history_filter
            .clone()
            .unwrap_or_else(|| "all".into());
        let all_rows = rows_of(&self.progress.recent, &self.activity);
        let any = !all_rows.is_empty();
        let unsolved_only = crate::prefs::get(cx)
            .puzzle_history_unsolved
            .unwrap_or(false);
        let rows: Vec<Row> = all_rows
            .into_iter()
            .filter(|row| filter == "all" || row.played_in == filter)
            .collect();
        let unsolved = rows.iter().filter(|row| !row.solved).count();
        let shown_count = rows.len();
        let rows: Vec<Row> = rows
            .into_iter()
            .filter(|row| !unsolved_only || !row.solved)
            .collect();
        let result_pills = result_pills(shown_count, unsolved, unsolved_only, &palette);
        let has_account = !self.account.is_empty();
        let header = self.render_header(any.then_some(result_pills), has_account, cx);
        let body: AnyElement = if shows_loading(self.loading.busy(), rows.is_empty()) {
            crate::widgets::loading_rows(
                "puzzles-lichess-loading",
                "Loading from Lichess…",
                6,
                &palette,
            )
            .into_any_element()
        } else if any && rows.is_empty() && unsolved_only && shown_count > 0 {
            div()
                .text_size(px(13.))
                .text_color(palette.text_muted)
                .child("Every one solved")
                .into_any_element()
        } else if any && rows.is_empty() {
            let label = mode_look(if filter == "all" { "practice" } else { &filter }).0;
            div()
                .text_size(px(13.))
                .text_color(palette.text_muted)
                .child(format!("No {label} puzzles yet"))
                .into_any_element()
        } else if rows.is_empty() {
            widgets::empty_state(icon("puzzle"), "No puzzles yet", None, &palette)
                .child(
                    h_flex().mt(px(8.)).child(
                        Button::new("puzzle-history-train")
                            .primary()
                            .icon(icon("puzzle"))
                            .label("Train")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryEvent::Train))),
                    ),
                )
                .into_any_element()
        } else {
            self.render_table(rows, &palette, cx)
        };
        let notes = self.render_notes(has_account, &palette, cx);
        page.child(
            v_flex()
                .gap(px(16.))
                .px(kchess_ui_nav::play_layout::side_padding(window))
                .pt(px(20.))
                .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                .children(self.summary(&palette))
                .child(
                    widgets::card(&palette)
                        .relative()
                        .child(self.area.probe(cx))
                        .child(header)
                        .children(notes)
                        .child(body),
                ),
        )
    }
}

impl PuzzleHistory {
    /// The mode and result filters, and Refresh with an account.
    fn render_header(
        &self,
        pills: Option<impl IntoElement>,
        has_account: bool,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .justify_between()
            .mb(px(8.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .flex_wrap()
                    .child(div().w(px(160.)).when(pills.is_some(), |slot| {
                        slot.child(Select::new(&self.filter).accessibility_label("Puzzle mode"))
                    }))
                    .children(pills),
            )
            .when(has_account, |row| {
                row.child(
                    Button::new("puzzle-history-refresh")
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label("Refresh")
                        .tooltip("Load the latest puzzle history from Lichess")
                        .loading(self.loading.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.load_activity(true, cx))),
                )
            })
    }

    /// The puzzles played, newest first, under their column titles in a wide card.
    fn render_table(&self, rows: Vec<Row>, palette: &Palette, cx: &Context<Self>) -> AnyElement {
        let now = jiff::ZonedDateTime::now();
        let muted = palette.text_muted;
        // Every column fits only in a wide card; a narrower one puts the themes first and the
        // rest on a line under them, so nothing is squeezed out or cut off.
        let compact = compact(self.area.size().width);
        let head = (!compact).then(|| {
            h_flex()
                .px(px(12.))
                .pb(px(8.))
                .gap(px(12.))
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted)
                .child(div().w(px(96.)).child("RESULT"))
                .child(div().w(px(120.)).child("MODE"))
                .child(div().flex_1().child("THEMES"))
                .child(div().w(px(130.)).child("MOVES"))
                .child(div().w(px(56.)).child("RATING"))
                .child(div().w(px(110.)).child("PLAYED"))
                .child(div().w(px(120.)))
        });
        let list = rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| self.render_row(index, row, compact, &now, palette, cx));
        v_flex().children(head).children(list).into_any_element()
    }

    /// One puzzle played: its result, mode, themes, moves, rating and when, and its actions.
    fn render_row(
        &self,
        index: usize,
        row: Row,
        compact: bool,
        now: &jiff::ZonedDateTime,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let muted = palette.text_muted;
        let (label, glyph, tip) = mode_look(row.mode);
        let themes: Vec<String> = row
            .puzzle
            .themes
            .iter()
            .map(|theme| theme_name(theme, &self.themes))
            .collect();
        let rating = format!("{}", row.puzzle.rating);
        let played = played_text(row.at, now);
        let badge = div().w(px(96.)).flex_none().child(
            widgets::badge(row.badge.0, row.badge.1, palette)
                .w(px(80.))
                .justify_center(),
        );
        let mode = h_flex()
            .id(("puzzle-mode", index))
            .flex_none()
            .gap(px(8.))
            .text_color(muted)
            .tooltip(move |window, cx| {
                let tip = if compact {
                    format!("{label}: {tip}")
                } else {
                    tip.to_string()
                };
                gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
            })
            .child(glyph.size(px(14.)))
            .when(compact, |mode| mode.aria_label(label))
            .when(!compact, |mode| mode.w(px(120.)).child(label));
        let actions = row_actions(index, &row, cx);
        let line = h_flex()
            .id(("puzzle-attempt", index))
            .px(px(12.))
            .py(px(8.))
            .gap(px(12.))
            .rounded(radii::BOX)
            .text_size(px(13.))
            .hover(|row| row.bg(palette.accented))
            .child(badge)
            .child(mode);
        if compact {
            let details = [row.moves.clone(), Some(rating), Some(played)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            line.child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(themes.join(", ")))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(details),
                    ),
            )
            .child(actions)
        } else {
            line.child(div().flex_1().min_w_0().truncate().child(themes.join(", ")))
                .child(
                    div()
                        .w(px(130.))
                        .text_color(if row.moves.is_some() {
                            muted
                        } else {
                            palette.border_accented
                        })
                        .child(row.moves.unwrap_or_else(|| "—".into())),
                )
                .child(div().w(px(56.)).child(rating))
                .child(div().w(px(110.)).text_color(muted).child(played))
                .child(actions)
        }
    }

    /// Reconnect when Lichess needs permission, else the last load's failure.
    fn render_notes(
        &self,
        has_account: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if has_account && self.reconnect {
            Some(
                h_flex()
                    .justify_between()
                    .gap(px(12.))
                    .mb(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(palette.text_muted)
                            .child("Lichess needs your permission to show its puzzle history"),
                    )
                    .child(
                        Button::new("puzzle-history-reconnect")
                            .outline()
                            .small()
                            .icon(icon("log-in"))
                            .label("Reconnect")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryEvent::Reconnect))),
                    )
                    .into_any_element(),
            )
        } else {
            self.loading
                .error()
                .cloned()
                .filter(|_| has_account)
                .map(|error| {
                    div()
                        .mb(px(8.))
                        .text_size(px(13.))
                        .text_color(palette.error)
                        .child(error)
                        .into_any_element()
                })
        }
    }
}

/// Try again and the analysis board, for one puzzle played.
fn row_actions(index: usize, row: &Row, cx: &Context<PuzzleHistory>) -> Div {
    let (retry, analysed, wrong) = (row.puzzle.clone(), row.puzzle.clone(), row.wrong.clone());
    h_flex()
        .w(px(120.))
        .flex_none()
        .gap(px(4.))
        .child(
            Button::new(("puzzle-retry", index))
                .outline()
                .small()
                .label("Try again")
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(HistoryEvent::Retry(retry.clone()))),
                ),
        )
        .child(
            Button::new(("puzzle-analyse", index))
                .ghost()
                .small()
                .icon(icon("microscope"))
                .tooltip("Analysis board")
                .accessibility_label("Open on the analysis board")
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(HistoryEvent::Analyse(analysed.clone(), wrong.clone()))
                })),
        )
}

/// All puzzles or the unsolved ones, each with its count.
fn result_pills(
    shown_count: usize,
    unsolved: usize,
    unsolved_only: bool,
    palette: &Palette,
) -> impl IntoElement {
    widgets::pills(
        "puzzle-history-result",
        vec![
            Pill {
                icon: None,
                label: "All".into(),
                badge: Some(shown_count.to_string().into()),
                disabled: false,
            },
            Pill {
                icon: None,
                label: "Not solved".into(),
                badge: Some(unsolved.to_string().into()),
                // An empty filter cannot lead anywhere; the chosen one stays reachable.
                disabled: unsolved == 0 && !unsolved_only,
            },
        ],
        usize::from(unsolved_only),
        |index, _, cx| {
            crate::prefs::set(cx, ViewPreference::PuzzleHistoryUnsolved(Some(index == 1)))
        },
        true,
        palette,
    )
}

/// The loading line stands in for the rows only while a load runs and there is nothing to show;
/// a refresh over rows already shown keeps them.
fn shows_loading(busy: bool, no_rows: bool) -> bool {
    busy && no_rows
}

#[cfg(test)]
mod tests {
    use super::{PuzzleHistory, compact, rows_of, shows_loading};
    use gpui_kit::AppContext as _;
    use kchess_ui_board::testing::Started;

    /// Signing out while an account's puzzle activity loaded kept the request current: its
    /// answer then filled the page with that account's attempts, under no account.
    #[gpui_kit::test]
    fn activity_for_an_account_that_is_gone_does_not_land(cx: &mut gpui_kit::TestAppContext) {
        let mut app = Started::new(cx);
        let (loading, stale) = app.with_window(|window, cx| {
            let page = cx.new(|cx| PuzzleHistory::new(Vec::new(), window, cx));
            page.update(cx, |page, cx| {
                page.shown("Alice".into(), cx);
                let asked = page.loading.current();
                page.shown(String::new(), cx);
                (page.loading.busy(), page.loading.is_current(asked))
            })
        });
        assert!(!loading && !stale);
    }

    /// The loading line shows only while loading with no rows; rows already shown stay through a
    /// refresh, and an idle empty page shows its own empty state.
    #[test]
    fn loading_replaces_only_an_empty_list_while_busy() {
        assert!(shows_loading(true, true));
        assert!(!shows_loading(true, false));
        assert!(!shows_loading(false, true));
        assert!(!shows_loading(false, false));
    }

    /// The columns need about 900 px: a 1024-wide window's card (about 700) once squeezed the
    /// themes out and pushed the buttons past its edge, so it takes two lines a row; a 1320-wide
    /// one's (about 1000) keeps the columns.
    #[test]
    fn rows_take_two_lines_in_a_narrow_card() {
        use gpui_kit::px;
        assert!(compact(px(540.)));
        assert!(compact(px(700.)));
        assert!(!compact(px(1000.)));
        assert!(!compact(px(0.)));
    }
    use serde_json::json;

    #[test]
    fn lichess_records_of_attempts_kept_here_are_left_out() {
        let puzzle =
            |id: &str| json!({ "id": id, "fen": "", "solution": [], "rating": 1500, "themes": [] });
        let local = vec![
            serde_json::from_value(json!({
                "id": 1, "at": 1_000_000, "day": "1970-01-01", "outcome": "partial",
                "mode": "rated", "retry": false, "hinted": false, "found": 1, "total": 3,
                "wrong": 2, "puzzle": puzzle("abc")
            }))
            .expect("an attempt"),
        ];
        let lichess = vec![
            serde_json::from_value(
                json!({ "date": 1_060_000, "win": false, "puzzle": puzzle("abc") }),
            )
            .expect("an entry"),
            serde_json::from_value(
                json!({ "date": 2_000_000, "win": true, "puzzle": puzzle("def") }),
            )
            .expect("an entry"),
        ];
        let rows = rows_of(&local, &lichess);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].mode, "lichess");
        assert_eq!(rows[1].moves.as_deref(), Some("1/3 moves · 2 wrong"));
        assert_eq!(rows[1].badge.0, "Partial");
    }
}
