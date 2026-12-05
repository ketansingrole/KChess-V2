//! Your mistakes: positions from your reviewed games where you went wrong,
//! solved again on a schedule the core keeps (a right answer doubles the wait, a wrong one brings
//! it back in ten minutes), and the games they come from.

use kchess_contracts::calls;
use kchess_ui_app::log::ResultExt as _;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::check::LibraryId;
use kchess_contracts::types::{
    Drill, InsightsQuery, MissedTactic, MistakeGame, ProfileArea, Puzzle, ReviewSide,
};

use crate::core::AppCore;
use crate::puzzle_board::{PuzzleBoard, PuzzleBoardEvent};
use crate::theme::{Palette, judgment_color};
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, side_padding, tab_bar_height};

/// Answered right this many times in a row, a position is next due in four days or more: learned
/// rather than still learning.
const LEARNED_STREAK: f64 = 3.;
const GAMES_SHOWN: usize = 8;
/// What counts as due is looked at again every minute.
const CLOCK: Duration = Duration::from_secs(60);

/// A drill as a puzzle for the board.
fn puzzle(item: &Drill) -> Puzzle {
    Puzzle {
        id: item.id.clone(),
        fen: item.fen.clone(),
        last_move: None,
        solution: item.solution.clone(),
        rating: 0.,
        themes: Vec::new(),
        plays: None,
        game_id: None,
        variant: item.variant.unwrap_or_default(),
    }
}

/// A game's title: your opponent when your side is known, else the players.
fn title(game: &MistakeGame) -> String {
    let (white, black) = (
        game.white.as_deref().unwrap_or_default(),
        game.black.as_deref().unwrap_or_default(),
    );
    match game.player.map(|player| player.fold_wb("white", "black")) {
        Some(player) => {
            let opponent = if player == "white" { black } else { white };
            if opponent.is_empty() {
                format!("You as {player}")
            } else {
                format!("vs {opponent}")
            }
        }
        None if !white.is_empty() && !black.is_empty() => format!("{white} – {black}"),
        None => "Analysis board game".into(),
    }
}

/// How many of a game's drills have each judgment.
fn judgment_counts(items: &[&Drill]) -> Vec<(&'static str, String)> {
    let count = |judgment: &str| {
        items
            .iter()
            .filter(|item| item.judgment == judgment)
            .count() as u32
    };
    crate::reviews::judgment_counts(&ReviewSide {
        blunder: count("blunder"),
        mistake: count("mistake"),
        inaccuracy: count("inaccuracy"),
        ..ReviewSide::default()
    })
}

/// The mistakes trainer's actions, as its buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MistakeAction {
    Flip,
    Hint,
    Solution,
    /// The next due position, from a drill.
    Next,
    /// The due positions, from the overview.
    Due,
    Early,
}

pub struct Mistakes {
    items: Vec<Drill>,
    /// The overview's load: until the saved drills arrive, "no mistakes yet" would not be true.
    loading: crate::loading::Loading,
    /// The latest read or answer of the drills, each with them all: the core answers them in any
    /// order. A read from before a drill was answered, arriving after, made it due again.
    items_reads: crate::loading::Epoch,
    games: Vec<MistakeGame>,
    has_accounts: bool,
    /// The drill on the board, or none on the home view.
    current: Option<String>,
    /// The kind of tactic practised, from Insights: the drills of that kind alone.
    tactic: Option<MissedTactic>,
    /// The first drill of `tactic` goes on the board once the drills with it have arrived.
    start_tactic: bool,
    /// The drills of `tactic` are being added: until they are, a read without them still waits.
    tactic_asked: bool,
    done: bool,
    show_all: bool,
    now: f64,
    puzzle: Entity<PuzzleBoard>,
    layout: PlayLayout,
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Mistakes {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Mistakes {
        let puzzle = cx.new(|cx| {
            let mut board = PuzzleBoard::new(false, window, cx);
            board.take_next();
            board
        });
        let trainer = cx.entity().downgrade();
        let subscriptions = vec![
            cx.subscribe(
                &puzzle,
                |this, _, event: &PuzzleBoardEvent, cx| match event {
                    PuzzleBoardEvent::Outcome { win, .. } => {
                        if let Some(id) = this.current.clone() {
                            this.answered(&id, *win, cx);
                        }
                    }
                    PuzzleBoardEvent::Done => {
                        this.done = true;
                        cx.notify();
                    }
                    PuzzleBoardEvent::Next => this.act(MistakeAction::Next, cx),
                    PuzzleBoardEvent::Move { .. } => {}
                },
            ),
            // Another window added or answered drills: the overview lists the profile's.
            crate::core::profile_changes(cx, &[ProfileArea::Drills], move |cx| {
                trainer.update(cx, |trainer, cx| trainer.reload(cx)).ok();
            }),
        ];
        let clock = crate::timer::every(CLOCK, cx, |this, cx| {
            this.now = kchess_games::now_ms();
            cx.notify();
            true
        });
        let mut trainer = Mistakes {
            items: Vec::new(),
            loading: Default::default(),
            items_reads: Default::default(),
            games: Vec::new(),
            has_accounts: false,
            current: None,
            tactic: None,
            start_tactic: false,
            tactic_asked: false,
            done: false,
            show_all: false,
            now: kchess_games::now_ms(),
            puzzle,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab>),
            _clock: clock,
            _subscriptions: subscriptions,
        };
        trainer.shown(cx);
        trainer
    }

    /// The tab was opened: the overview, with the drills and games as they are now.
    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.current = None;
        self.tactic = None;
        self.start_tactic = false;
        self.done = false;
        self.show_all = false;
        self.reload(cx);
    }

    /// Nothing is saved and nothing is on its way: "No mistakes yet" is true.
    fn nothing_saved(&self) -> bool {
        self.items.is_empty() && !self.loading.busy()
    }

    /// The drills and games as they are now; a drill on the board stays.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.now = kchess_games::now_ms();
        let turn = self.loading.start();
        let read = self.items_reads.start();
        let core = cx.global::<AppCore>().clone();
        let (library, games, data) = (
            core.request(calls::Mistakes {}),
            core.request(calls::MistakeGames {}),
            core.request(calls::LoadData {}),
        );
        cx.spawn(async move |this, cx| {
            let (library, games, data) = (library.await, games.await, data.await);
            this.update(cx, |this, cx| {
                // A failure to load is the last load's: one that worked clears it.
                if !this.loading.settle(turn, "mistake-trainer", &library) {
                    return;
                }
                if let Ok(mistakes) = library
                    && this.items_reads.is_current(read)
                {
                    this.items = mistakes;
                    this.start_pending(cx);
                    // Read after the tactic's drills were added: none of the kind can be practised.
                    if !this.tactic_asked {
                        this.start_tactic = false;
                    }
                }
                match games {
                    Ok(games) => this.games = games,
                    Err(cause) => crate::log::write(
                        Level::Warn,
                        "mistake-trainer",
                        &format!("Loading the games failed: {}", cause.message),
                    ),
                }
                if let Some(data) = data.warn_on_err() {
                    this.has_accounts = !data.accounts.is_empty();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Practise the drills of `tactic` alone: those of `query`'s reviewed games are added first,
    /// then the first goes on the board.
    pub(crate) fn practise_tactic(
        &mut self,
        query: InsightsQuery,
        tactic: MissedTactic,
        cx: &mut Context<Self>,
    ) {
        self.tactic = Some(tactic);
        self.start_tactic = true;
        self.tactic_asked = true;
        self.current = None;
        self.done = false;
        let turn = self.loading.start();
        let read = self.items_reads.start();
        let added = cx
            .global::<AppCore>()
            .request(calls::PractiseTactic { query, tactic });
        cx.spawn(async move |this, cx| {
            let added = added.await;
            this.update(cx, |this, cx| {
                this.tactic_asked = false;
                this.loading.answered(turn);
                match added {
                    Ok(added) if this.items_reads.is_current(read) => {
                        this.items = added.items;
                        this.start_pending(cx);
                        // None of the kind can be practised: the overview says so.
                        this.start_tactic = false;
                        this.loading.clear_error();
                    }
                    // A read started since may have read before these drills were added: read
                    // again, after them.
                    Ok(_) => this.reload(cx),
                    Err(cause) => {
                        this.start_tactic = false;
                        this.loading.failed("mistake-trainer", &cause);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The first drill of the tactic practised, once its drills are in.
    fn start_pending(&mut self, cx: &mut Context<Self>) {
        if self.start_tactic && self.pool().next().is_some() {
            self.start_tactic = false;
            self.next(true, cx);
        }
    }

    /// Every drill, back from practising one kind of tactic.
    fn practise_all(&mut self, cx: &mut Context<Self>) {
        self.tactic = None;
        self.start_tactic = false;
        cx.notify();
    }

    /// The drills practised: those of the tactic chosen, or all.
    fn pool(&self) -> impl Iterator<Item = &Drill> {
        self.items
            .iter()
            .filter(|item| self.tactic.is_none() || item.tactic == self.tactic)
    }

    /// The kind of tactic practised alone, if one is.
    #[cfg(any(test, feature = "test-support"))]
    pub fn tactic(&self) -> Option<MissedTactic> {
        self.tactic
    }

    /// The drill on the board.
    #[cfg(any(test, feature = "test-support"))]
    pub fn current(&self) -> Option<&Drill> {
        let current = self.current.as_deref()?;
        self.items.iter().find(|item| item.id == current)
    }

    fn due(&self) -> Vec<&Drill> {
        self.pool()
            .filter(|item| item.due_at_ms() <= self.now)
            .collect()
    }

    /// How many drills are due, as the overview counts them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn due_count(&self) -> usize {
        self.due().len()
    }

    /// The board the drills are played on.
    #[cfg(any(test, feature = "test-support"))]
    pub fn board(&self) -> &Entity<PuzzleBoard> {
        &self.puzzle
    }

    #[cfg(any(test, feature = "test-support"))]
    // Test code, which other crates' tests build too: drills written as the core lists them.
    #[allow(clippy::expect_used, clippy::disallowed_types)]
    pub fn seed(&mut self, items: Vec<serde_json::Value>, cx: &mut Context<Self>) {
        // A drill as the core lists it, with what a test leaves out filled in.
        self.items = items
            .into_iter()
            .map(|item| {
                let mut drill =
                    serde_json::json!({ "judgment": "mistake", "dueAt": 0, "streak": 0, "attempts": 0 });
                for (key, value) in item.as_object().into_iter().flatten() {
                    drill[key] = value.clone();
                }
                serde_json::from_value(drill).expect("a drill")
            })
            .collect();
        cx.notify();
    }

    /// What the trainer's buttons can do now: the drill's, or the overview's.
    pub fn actions(&self) -> Vec<MistakeAction> {
        let due = !self.due().is_empty();
        let mut actions = Vec::new();
        if self.current.is_some() {
            if !self.done {
                actions.extend([MistakeAction::Hint, MistakeAction::Solution]);
            }
            actions.push(MistakeAction::Flip);
            if due {
                actions.push(MistakeAction::Next);
            }
        } else if self.items.is_empty() {
            return actions;
        } else if due {
            actions.push(MistakeAction::Due);
        }
        actions.push(MistakeAction::Early);
        actions
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: MistakeAction, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        match action {
            MistakeAction::Flip => self.puzzle.update(cx, |board, cx| board.flip(cx)),
            MistakeAction::Hint => self.puzzle.update(cx, |board, cx| board.hint(cx)),
            MistakeAction::Solution => self.puzzle.update(cx, |board, cx| board.show_solution(cx)),
            MistakeAction::Next | MistakeAction::Due => self.next(false, cx),
            MistakeAction::Early => self.next(true, cx),
        }
    }

    /// The next position: the one due longest, or with `all` the next one at all (Review early).
    fn next(&mut self, all: bool, cx: &mut Context<Self>) {
        let mut candidates: Vec<&Drill> = if all {
            self.pool().collect()
        } else {
            self.due()
        };
        candidates.sort_by(|a, b| a.due_at_ms().total_cmp(&b.due_at_ms()));
        let current = self.current.as_deref();
        let item = candidates
            .iter()
            .find(|item| self.done || Some(item.id.as_str()) != current)
            .map(|item| (*item).clone());
        // The position on the board is the only one left: keep it rather than blank the board.
        if item.is_none()
            && candidates
                .iter()
                .any(|item| Some(item.id.as_str()) == current)
        {
            return;
        }
        self.done = false;
        self.current = item.as_ref().map(|item| item.id.clone());
        if let Some(item) = item {
            self.puzzle
                .update(cx, |board, cx| board.start(puzzle(&item), None, cx));
        }
        cx.notify();
    }

    /// Schedule the drill again: sooner when it went wrong.
    fn answered(&mut self, id: &str, clean: bool, cx: &mut Context<Self>) {
        let answer = cx.global::<AppCore>().request(calls::AnswerMistake {
            id: LibraryId(id.to_string()),
            solved: clean,
        });
        let turn = self.items_reads.start();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(items) => {
                        if this.items_reads.is_current(turn) {
                            this.items = items;
                        }
                        this.loading.clear_error();
                    }
                    Err(cause) => this.loading.failed("mistakes", &cause),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A key for the drill on the board: once it is over Return or Space goes on to the next due
    /// position (as on Puzzles), and the arrows, Home and End step through its moves.
    /// Whether the key was taken.
    pub(crate) fn key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.current.is_none() {
            return false;
        }
        if matches!(key, "enter" | "space")
            && self.done
            && self.actions().contains(&MistakeAction::Next)
        {
            self.next(false, cx);
            return true;
        }
        self.puzzle.update(cx, |board, cx| board.step(key, cx))
    }

    fn render_practice(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (board_size, panel_height) = self
            .layout
            .board_and_panel(self.puzzle.read(cx).around(), window);
        let due = self.due().len();
        let hinted = self.puzzle.read(cx).hinted();
        let panel = widgets::side_panel(palette)
            .id("mistakes-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(
                v_flex()
                    .child(widgets::heading(self.heading(), palette))
                    .child(widgets::hint(
                        format!("{due} due · {} saved", self.pool().count()),
                        palette,
                    )),
            )
            .children(self.loading.error().cloned().map(|error| {
                div()
                    .text_size(px(14.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.done, |panel| {
                panel.child(
                    div()
                        .text_size(px(14.))
                        .child("Position completed. Your next revisit has been scheduled."),
                )
            })
            .when(!self.done, |panel| {
                panel.child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            Button::new("mistake-hint")
                                .when(hinted, |button| button.primary())
                                .when(!hinted, |button| button.outline())
                                .label("Hint: piece to move")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.puzzle.update(cx, |board, cx| board.hint(cx))
                                })),
                        )
                        .child(
                            Button::new("mistake-solution")
                                .ghost()
                                .label("Show solution")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.puzzle.update(cx, |board, cx| board.show_solution(cx))
                                })),
                        ),
                )
            })
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        Button::new("mistake-next")
                            .primary()
                            .label("Next due position")
                            .disabled(due == 0)
                            .on_click(cx.listener(|this, _, _, cx| this.next(false, cx))),
                    )
                    .child(
                        Button::new("mistake-early")
                            .outline()
                            .label("Review early")
                            .on_click(cx.listener(|this, _, _, cx| this.next(true, cx))),
                    ),
            );
        let board_column = div().w(board_size).flex_none().child(self.puzzle.clone());
        div()
            .size_full()
            .child(
                self.layout
                    .render("mistakes", board_column, panel, window, cx),
            )
            .into_any_element()
    }

    /// The trainer's heading: the tactic practised, or all your mistakes.
    fn heading(&self) -> &'static str {
        self.tactic
            .map_or("Practice your mistakes", MissedTactic::label)
    }

    fn render_games(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<impl IntoElement> {
        if self.games.is_empty() {
            return None;
        }
        let shown = if self.show_all {
            self.games.len()
        } else {
            GAMES_SHOWN
        };
        let rows = self
            .games
            .iter()
            .take(shown)
            .enumerate()
            .map(|(index, game)| {
                let key = game.key.as_str();
                let items: Vec<&Drill> = self
                    .items
                    .iter()
                    .filter(|item| item.id.starts_with(&format!("{key}:")))
                    .collect();
                let due = items
                    .iter()
                    .filter(|item| item.due_at_ms() <= self.now)
                    .count();
                let positions = items.len();
                let sub = format!(
                    "{} · {positions} {}{}",
                    crate::game::game_date(game.played_at),
                    if positions == 1 {
                        "position"
                    } else {
                        "positions"
                    },
                    if due > 0 {
                        format!(" · {due} due")
                    } else {
                        String::new()
                    }
                );
                let side = game.player;
                h_flex()
                    .gap(px(8.))
                    .py(px(8.))
                    .when(index > 0, |row| {
                        row.border_t_1().border_color(palette.border)
                    })
                    // Your side; the slot stays when it is not known, so the titles line up.
                    .child(match side {
                        Some(side) => widgets::side_dot(side),
                        None => div().size(px(9.)).flex_none(),
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title(game)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .child(sub),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_x(px(8.))
                            .gap_y(px(2.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .children(judgment_counts(&items).into_iter().map(
                                |(judgment, text)| {
                                    div()
                                        .text_color(judgment_color(judgment, palette.dark))
                                        .child(text)
                                },
                            )),
                    )
                    .child({
                        let (practised, all) = (game.clone(), self.items.clone());
                        Button::new(SharedString::from(format!("practise-game-{index}")))
                            .outline()
                            .small()
                            .label("Practice")
                            .accessibility_label(format!(
                                "Practice {}, {}",
                                title(game),
                                crate::game::game_date(game.played_at)
                            ))
                            .on_click(move |_, window, cx| {
                                kchess_ui_board::analysis::open(
                                    kchess_ui_board::analysis::Open::Practise {
                                        game: practised.clone(),
                                        items: all.clone(),
                                    },
                                    window,
                                    cx,
                                )
                            })
                    })
            });
        Some(
            widgets::card(palette)
                .child(
                    h_flex()
                        .justify_between()
                        .gap(px(8.))
                        .child(widgets::heading("Games", palette))
                        .when(self.has_accounts, |head| {
                            head.child(
                                Button::new("mistakes-insights")
                                    .link()
                                    .small()
                                    .icon(icon("chart-pie"))
                                    .label("Insights")
                                    .on_click(|_, window, cx| {
                                        kchess_ui_nav::shell::open(Page::Insights, window, cx)
                                    }),
                            )
                        }),
                )
                .child(v_flex().mt(px(8.)).children(rows))
                .when(self.games.len() > GAMES_SHOWN && !self.show_all, |card| {
                    card.child(
                        h_flex().child(
                            Button::new("mistakes-all-games")
                                .link()
                                .small()
                                .label(format!("Show all {} games", self.games.len()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_all = true;
                                    cx.notify();
                                })),
                        ),
                    )
                }),
        )
    }

    fn render_home(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let due = self.due().len();
        let pool = self.pool().count();
        let learned = self
            .pool()
            .filter(|item| item.streak() >= LEARNED_STREAK)
            .count();
        let stat = |label: &'static str, value: usize| {
            v_flex()
                .flex_1()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(label),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .text_size(px(28.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(value.to_string()),
                )
        };
        let overview = widgets::card(palette)
            .child(
                h_flex()
                    .justify_between()
                    .gap(px(8.))
                    .child(widgets::heading(self.heading(), palette))
                    .when(self.tactic.is_some(), |head| {
                        head.child(
                            Button::new("mistakes-all")
                                .link()
                                .small()
                                .label("All mistakes")
                                .on_click(cx.listener(|this, _, _, cx| this.practise_all(cx))),
                        )
                    }),
            )
            .children(self.loading.error().cloned().map(|error| {
                div()
                    .text_size(px(14.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.nothing_saved(), |card| {
                card.child(
                    widgets::empty_state(
                        icon("book-alert"),
                        "No mistakes yet",
                        Some(
                            "When you review one of your games, its mistakes are added here".into(),
                        ),
                        palette,
                    )
                    .py(px(24.))
                    .child(
                        Button::new("review-a-game")
                            .primary()
                            .icon(icon("history"))
                            .label("Review a game")
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::History, window, cx)
                            }),
                    ),
                )
            })
            .when(!self.items.is_empty(), |card| {
                card.child(
                    h_flex()
                        .mt(px(12.))
                        .max_w(px(420.))
                        .gap(px(12.))
                        .child(stat("Due now", due))
                        .child(stat("Learning", pool - learned))
                        .child(stat("Learned", learned)),
                )
                .when(due == 0, |card| {
                    card.child(div().mt(px(12.)).child(widgets::hint(
                        if pool == 0 && !self.loading.busy() {
                            "No positions of this kind to practise"
                        } else {
                            "You're caught up"
                        },
                        palette,
                    )))
                })
                .child(
                    h_flex()
                        .mt(px(12.))
                        .gap(px(8.))
                        .child(
                            Button::new("practice-due")
                                .primary()
                                .label("Practice due positions")
                                .disabled(due == 0)
                                .on_click(cx.listener(|this, _, _, cx| this.next(false, cx))),
                        )
                        .child(
                            Button::new("practice-early")
                                .outline()
                                .label("Review early")
                                .on_click(cx.listener(|this, _, _, cx| this.next(true, cx))),
                        ),
                )
            });
        div()
            .id("mistakes-home")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(px(14.))
                    .px(side_padding(window))
                    .pt(kchess_ui_nav::play_layout::PAGE_TOP)
                    .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                    .child(overview)
                    .children(self.render_games(cx, palette)),
            )
            .into_any_element()
    }
}

impl Render for Mistakes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        if self.current.is_some() {
            self.render_practice(window, cx, &palette)
        } else {
            self.render_home(window, cx, &palette)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MistakeGame, judgment_counts, title};
    use serde_json::{Value, json};

    /// A failed load's error stayed on the overview after a later load worked.
    #[gpui_kit::test]
    fn a_load_that_works_clears_an_earlier_failure(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| {
            let page = cx.new(|cx| super::Mistakes::new(window, cx));
            page.update(cx, |page, cx| {
                page.loading.show_error("The library could not be read");
                page.shown(cx);
            });
            page
        });
        app.wait_for("the overview to load", |_, cx| {
            !page.read(cx).loading.busy()
        });
        let error = app.with_window(|_, cx| page.read(cx).loading.error().cloned());
        assert_eq!(error, None);
    }

    fn drill() -> kchess_contracts::types::Drill {
        serde_json::from_value(json!({
            "id": "k:1", "fen": "", "solution": [], "judgment": "mistake",
            "dueAt": 0, "streak": 0, "attempts": 0,
        }))
        .expect("a drill")
    }

    /// "No mistakes yet" shows only when no drill is saved and none is on its way.
    #[gpui_kit::test]
    fn no_mistakes_yet_is_said_only_when_none_are_saved_or_coming(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.with_window(|_, cx| {
            page.update(cx, |page, _| {
                page.loading.stop();
                assert!(page.nothing_saved(), "idle and empty");
                page.loading.start();
                assert!(!page.nothing_saved(), "busy and empty");
                page.items = vec![drill()];
                assert!(!page.nothing_saved(), "busy with a drill");
                page.loading.stop();
                assert!(!page.nothing_saved(), "idle with a drill");
            })
        });
    }

    /// Practising one kind of tactic counts and plays its drills alone, and starts the first of
    /// them only once drills of the kind have arrived.
    #[gpui_kit::test]
    fn one_kind_of_tactic_is_practised_alone_once_its_drills_arrive(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::AppContext as _;
        use kchess_contracts::types::MissedTactic;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let drill = |id: &str, tactic: Option<&str>| serde_json::json!({ "id": id, "fen": start, "solution": ["e2e4"], "tactic": tactic });
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.tactic = Some(MissedTactic::MissedFork);
                page.start_tactic = true;
                page.seed(vec![drill("hung:1", Some("hanging"))], cx);
                page.start_pending(cx);
                assert_eq!(page.current, None, "none of the kind yet: still waiting");
                page.seed(
                    vec![
                        drill("hung:1", Some("hanging")),
                        drill("fork:3", Some("missedFork")),
                        drill("plain:5", None),
                    ],
                    cx,
                );
                page.start_pending(cx);
                assert_eq!(page.current.as_deref(), Some("fork:3"));
                assert_eq!((page.due_count(), page.heading()), (1, "Forks missed"));
                // Back to every drill.
                page.practise_all(cx);
                assert_eq!(
                    (page.due_count(), page.heading()),
                    (3, "Practice your mistakes")
                );
            })
        });
    }

    /// The answer that adds a tactic's drills, overtaken by a read started after it (another
    /// window's change), reads them again, and that read ends the wait for the first drill of the
    /// kind: one arriving later, from a review, does not jump onto the board.
    #[gpui_kit::test]
    fn an_overtaken_answer_reads_again_and_stops_waiting(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_contracts::types::{InsightsQuery, MissedTactic};
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        let query = InsightsQuery {
            account: "Nobody".into(),
            speed: None,
            rated: None,
            days: None,
            variant: None,
        };
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.practise_tactic(query, MissedTactic::MissedFork, cx);
                assert!(page.loading.busy(), "adding them shows as loading");
                page.items_reads.start();
            })
        });
        app.wait_for("the answer and the read after it", |_, cx| {
            let page = page.read(cx);
            !page.tactic_asked && !page.loading.busy()
        });
        page.read_with(app.cx(), |page, _| {
            assert!(!page.start_tactic, "no longer waiting for a drill");
            assert_eq!(page.tactic, Some(MissedTactic::MissedFork));
            assert_eq!(page.current, None);
        });
    }

    /// The latest load's answer ends the loading and redraws the overview.
    #[gpui_kit::test]
    fn a_load_redraws_the_overview_when_it_answers(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        let redraws = std::rc::Rc::new(std::cell::Cell::new(0));
        let _watch = app.with_window(|_, cx| {
            let redraws = redraws.clone();
            cx.observe(&page, move |page, cx| {
                // Asking redraws too: only an answer, which ends the loading, counts.
                if !page.read(cx).loading.busy() {
                    redraws.set(redraws.get() + 1);
                }
            })
        });
        app.with_window(|_, cx| page.update(cx, |page, cx| page.shown(cx)));
        app.wait_for("the load", |_, cx| !page.read(cx).loading.busy());
        assert!(redraws.get() > 0, "the answer redraws the overview");
    }

    /// A drill answered is scheduled again by the core, and the answer clears an earlier failure
    /// from the overview.
    #[gpui_kit::test]
    fn an_answered_drill_clears_an_earlier_failure(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.loading.show_error("Saving failed");
                page.answered("nope:1", true, cx)
            })
        });
        app.wait_for("the failure cleared", |_, cx| {
            page.read(cx).loading.error().is_none()
        });
    }

    #[test]
    fn a_game_is_named_by_your_opponent() {
        let game = |value: Value| -> MistakeGame {
            let mut game = json!({ "key": "k", "fen": "", "moves": [], "playedAt": 0 });
            game.as_object_mut()
                .expect("an object")
                .extend(value.as_object().cloned().unwrap_or_default());
            serde_json::from_value(game).expect("a game")
        };
        let played = game(json!({ "white": "You", "black": "Stockfish", "player": "white" }));
        assert_eq!(title(&played), "vs Stockfish");
        assert_eq!(title(&game(json!({ "player": "black" }))), "You as black");
        assert_eq!(title(&game(json!({ "white": "A", "black": "B" }))), "A – B");
        assert_eq!(title(&game(json!({}))), "Analysis board game");
    }

    #[test]
    fn counts_read_worst_first() {
        let drill = |judgment: &str| -> kchess_contracts::types::Drill {
            serde_json::from_value(json!({
                "id": "k:1", "fen": "", "solution": [], "judgment": judgment,
                "dueAt": 0, "streak": 0, "attempts": 0,
            }))
            .expect("a drill")
        };
        let items = [drill("mistake"), drill("blunder"), drill("blunder")];
        let items: Vec<_> = items.iter().collect();
        let counts: Vec<String> = judgment_counts(&items)
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(counts, ["2 blunders", "1 mistake"]);
    }
}
