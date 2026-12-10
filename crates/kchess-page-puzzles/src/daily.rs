//! Puzzles → Daily: Lichess's puzzle of the day on its
//! own board, with the status panel the Train tab uses. A later UTC day brings the next one.
//! A lichess.org/training link opens its puzzle here instead, until Today's puzzle.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::Puzzle;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use super::{Theme, status_panel};
use crate::core::AppCore;
use crate::puzzle_board::PuzzleBoard;
use crate::theme::{Palette, radii};
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

/// The page's way out when the daily puzzle cannot be fetched.
pub(crate) enum DailyEvent {
    UseDownloaded,
}

impl EventEmitter<DailyEvent> for DailyPuzzle {}

pub(crate) struct DailyPuzzle {
    puzzle: Option<Puzzle>,
    error: Option<kchess_contracts::said::Said>,
    pub(crate) loading: bool,
    /// The UTC day the puzzle was fetched on.
    day: String,
    /// The id of a linked puzzle shown instead of the daily one.
    linked: Option<String>,
    /// The latest fetch: an answer to an earlier one is dropped.
    request: kchess_ui_app::loading::Epoch,
    board: Entity<PuzzleBoard>,
    themes: Vec<Theme>,
    layout: PlayLayout,
    /// Fetches the next day's puzzle once the day the shown one is from ends.
    rollover: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// Today, in UTC: Lichess's puzzle of the day changes when it does.
pub(crate) fn utc_day() -> String {
    crate::dates::utc_today_iso()
}

/// How long until the UTC day ends, and Lichess has a new puzzle of the day.
fn until_tomorrow() -> std::time::Duration {
    const DAY: i64 = 24 * 60 * 60;
    let into = jiff::Timestamp::now().as_second().rem_euclid(DAY);
    std::time::Duration::from_secs((DAY - into).unsigned_abs())
}

impl DailyPuzzle {
    /// The board, while it shows a puzzle.
    pub(super) fn shown_board(&self) -> Option<Entity<PuzzleBoard>> {
        self.puzzle.as_ref().map(|_| self.board.clone())
    }

    pub(crate) fn new(
        themes: Vec<Theme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DailyPuzzle {
        let board = cx.new(|cx| PuzzleBoard::new(true, window, cx));
        let mut daily = DailyPuzzle {
            puzzle: None,
            error: None,
            loading: false,
            day: String::new(),
            linked: None,
            request: Default::default(),
            _subscriptions: vec![cx.observe(&board, |_, _, cx| cx.notify())],
            board,
            themes,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            rollover: None,
        };
        daily.load(false, cx);
        daily
    }

    /// Fetch today's puzzle unless it is already shown (`force` fetches again): when the view is
    /// made, when the Puzzles page is shown again, and when the day ends.
    pub(crate) fn load(&mut self, force: bool, cx: &mut Context<Self>) {
        // A failed fetch stays on screen for Try again. One for the next day, with the day
        // before's still shown, is not on screen: it is asked again (yesterday's puzzle stayed).
        if self.loading
            || self.linked.is_some()
            || (!force && self.error.is_some() && self.puzzle.is_none())
            || (self.puzzle.is_some() && !force && self.day == utc_day())
        {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();
        let day = utc_day();
        let daily = cx.global::<AppCore>().lookup(calls::PuzzleDaily {});
        self.fetch(daily, day, cx);
    }

    /// Once the day the puzzle is from ends, the next day's.
    fn next_day(&mut self, cx: &mut Context<Self>) {
        let wait = until_tomorrow();
        self.rollover = Some(kchess_ui_app::timer::after(wait, cx, |this, cx| {
            this.load(false, cx)
        }));
    }

    /// Show the puzzle a lichess.org/training link names.
    pub(crate) fn open(&mut self, id: String, cx: &mut Context<Self>) {
        self.linked = Some(id.clone());
        self.loading = true;
        self.error = None;
        self.puzzle = None;
        cx.notify();
        let puzzle = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PuzzleById {
                id: kchess_contracts::check::PuzzleId::new(id)?,
            })
        }));
        self.fetch(puzzle, String::new(), cx);
    }

    /// Back to the puzzle of the day.
    fn today(&mut self, cx: &mut Context<Self>) {
        self.linked = None;
        self.puzzle = None;
        // A linked puzzle still on its way is dropped when it arrives (`request`).
        self.loading = false;
        self.load(true, cx);
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        match self.linked.clone() {
            Some(id) => self.open(id, cx),
            None => self.load(true, cx),
        }
    }

    fn fetch(
        &mut self,
        request: impl std::future::Future<
            Output = Result<kchess_contracts::types::Puzzle, kchess_contracts::CoreError>,
        > + 'static,
        day: String,
        cx: &mut Context<Self>,
    ) {
        let asked = self.request.start();
        let task = cx.spawn(async move |this, cx| {
            let daily = request.await;
            this.update(cx, |this, cx| {
                // An answer for a puzzle no longer asked for.
                if !this.request.is_current(asked) {
                    return;
                }
                this.loading = false;
                match daily {
                    Ok(puzzle) => {
                        this.board
                            .update(cx, |board, cx| board.start(puzzle.clone(), None, cx));
                        this.puzzle = Some(puzzle);
                        if !day.is_empty() {
                            this.day = day;
                            this.next_day(cx);
                        }
                    }
                    Err(cause) => {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "puzzles",
                            &format!("loading a puzzle failed: {}", cause.message),
                        );
                        this.error = Some(cause.said);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.request.hold(task);
    }
}

impl Render for DailyPuzzle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(self.board.read(cx).around(), window, cx);
        let board_column = if self.puzzle.is_some() {
            div()
                .w(board_size)
                .flex_none()
                .child(self.board.clone())
                .into_any_element()
        } else {
            let content = match &self.error {
                Some(error) => widgets::empty_state(
                    icon("triangle-alert"),
                    if self.linked.is_some() {
                        text::puzzles::COULD_NOT_GET_THE_PUZZLE
                    } else {
                        text::puzzles::COULD_NOT_GET_THE_DAILY_PUZZLE
                    },
                    text::said(error),
                    &palette,
                )
                .child(
                    h_flex()
                        .mt(space::M)
                        .gap(space::S)
                        .child(
                            Button::new("daily-downloaded")
                                .outline()
                                .label(text::puzzles::USE_DOWNLOADED_PUZZLES)
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(DailyEvent::UseDownloaded)),
                                ),
                        )
                        .child(
                            crate::widgets::try_again("daily-retry")
                                .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                        ),
                )
                .into_any_element(),
                None => h_flex()
                    .gap(space::S)
                    .text_color(palette.text_muted)
                    .child(crate::widgets::spinner(
                        crate::widgets::SpinnerSize::BesideText,
                    ))
                    .child(if self.linked.is_some() {
                        text::puzzles::FETCHING_THE_PUZZLE
                    } else {
                        text::puzzles::FETCHING_TODAYS_PUZZLE
                    })
                    .into_any_element(),
            };
            v_flex()
                .w(board_size)
                .h(board_size)
                .flex_none()
                .items_center()
                .justify_center()
                .p(space::XXL)
                .border_1()
                .border_color(palette.border)
                .rounded(radii::BOX)
                .bg(palette.elevated)
                .child(content)
                .into_any_element()
        };
        let panel = widgets::side_panel(&palette)
            .id("daily-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .when(self.linked.is_some(), |panel| {
                panel.child(
                    Button::new("daily-today")
                        .ghost()
                        .small()
                        .icon(icon("calendar-days"))
                        .label(text::puzzles::TODAYS_PUZZLE)
                        .on_click(cx.listener(|this, _, _, cx| this.today(cx))),
                )
            })
            .when_some(self.puzzle.as_ref(), |panel, _| {
                panel.child(status_panel(
                    &self.board,
                    &self.themes,
                    None,
                    false,
                    cx,
                    &palette,
                ))
            });
        self.layout
            .render("puzzle-daily", board_column, panel, window, cx)
    }
}
