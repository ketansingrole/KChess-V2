//! Puzzles → Storm · Streak · Rush (rules in `kchess_domain::training::rush`): timed and survival
//! runs over a ladder of puzzles from the database on this computer,
//! scored and kept here; Lichess's own Storm and Streak results beside the menu.

use crate::loading::{Epoch, Turn};
use kchess_contracts::calls;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{LocalLadderQuery, Puzzle, RunKind, RunRecord, RunSaved};
use kchess_domain::training::data::data;
use kchess_domain::training::rush::{
    RushChoice, RushConfig, RushEnd, RushState, RushVariant, combo_progress, format_run_clock,
};
use kchess_ui_app::runs::Records;

use super::stats::PuzzleStats;
use crate::core::AppCore;
use crate::game::puzzle::PuzzleStatus;
use crate::puzzle_board::{PuzzleBoard, PuzzleBoardEvent};
use crate::theme::{Palette, radii, tint};
use crate::widgets::{self, KeyboardFocus as _, Tone};
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

/// The opponent replies faster in a run.
const REPLY: Duration = Duration::from_millis(250);
/// The pause before the next puzzle: short after a solve, longer to see a miss.
const AFTER_SOLVE: Duration = Duration::from_millis(250);
const AFTER_MISS: Duration = Duration::from_millis(750);
const BONUS_SHOWN: Duration = Duration::from_millis(1200);

/// The kinds of run, and the order the menu offers them in.
fn runs() -> (
    &'static BTreeMap<RushChoice, RushConfig>,
    &'static [RushChoice],
) {
    (&data().rush_configs, &data().rush_choices)
}

/// The state before any run: nothing scored, no clock.
fn no_run() -> RushState {
    RushState {
        score: 0.,
        moves: 0.,
        mistakes: 0.,
        combo: 0.,
        max_combo: 0.,
        time_left_ms: None,
        skips_left: 0.,
        highest: 0.,
        bonus_ms: 0.,
        over: None,
    }
}

/// What a run's buttons do, as Quick Pick offers them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RushAction {
    Start,
    Skip,
    End,
    Again,
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Menu,
    Loading,
    Running,
    Over,
}

pub(crate) struct PuzzleRush {
    configs: &'static BTreeMap<RushChoice, RushConfig>,
    choices: &'static [RushChoice],
    choice: RushChoice,
    pub(crate) stage: Stage,
    error: Option<String>,
    ladder: Vec<Puzzle>,
    index: usize,
    state: RushState,
    /// `runSummary` by kind of run.
    summaries: BTreeMap<RunKind, Records>,
    saved: Option<RunSaved>,
    bonus: Option<f64>,
    started: Option<Instant>,
    last_tick: Option<Instant>,
    elapsed: Duration,
    locked: bool,
    warned: bool,
    /// Bumped when a run starts or ends, so timers of the last one do nothing.
    generation: Epoch,
    board: Entity<PuzzleBoard>,
    layout: PlayLayout,
    timers: Vec<Task<()>>,
    /// Lichess's Storm results, shown beside the menu.
    stats: Entity<PuzzleStats>,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleRush {
    pub(crate) fn new(
        stats: Entity<PuzzleStats>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PuzzleRush {
        let (configs, choices) = runs();
        let board = cx.new(|cx| {
            let mut board = PuzzleBoard::new(false, window, cx);
            board.for_runs(REPLY);
            board
        });
        let subscriptions = vec![
            cx.subscribe(
                &board,
                |this, _, event: &PuzzleBoardEvent, cx| match event {
                    PuzzleBoardEvent::Move { correct, .. } => this.on_move(*correct, cx),
                    PuzzleBoardEvent::Done => this.on_done(cx),
                    PuzzleBoardEvent::Outcome { .. } | PuzzleBoardEvent::Next => {}
                },
            ),
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&stats, |_, _, cx| cx.notify()),
        ];
        let state = configs
            .get(&RushChoice::Storm)
            .map_or_else(no_run, RushState::new);
        let mut rush = PuzzleRush {
            configs,
            choices,
            choice: RushChoice::Storm,
            stage: Stage::Menu,
            error: None,
            ladder: Vec::new(),
            index: 0,
            state,
            summaries: BTreeMap::new(),
            saved: None,
            bonus: None,
            started: None,
            last_tick: None,
            elapsed: Duration::ZERO,
            locked: false,
            warned: false,
            generation: Epoch::default(),
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab>),
            timers: Vec::new(),
            stats,
            _subscriptions: subscriptions,
        };
        rush.load_summaries(cx);
        rush
    }

    fn config(&self) -> Option<&'static RushConfig> {
        self.configs.get(&self.choice)
    }

    fn title_of(&self, key: RushChoice) -> String {
        self.configs
            .get(&key)
            .map_or(key.as_str(), |config| config.title.as_str())
            .to_string()
    }

    fn load_summaries(&mut self, cx: &mut Context<Self>) {
        for kind in [RunKind::Storm, RunKind::Streak, RunKind::Rush] {
            self.summaries.entry(kind).or_default().load(
                kind,
                "puzzles",
                move |this: &mut Self| this.records(kind),
                cx,
            );
        }
    }

    /// The saved runs of a kind.
    fn records(&mut self, kind: RunKind) -> &mut Records {
        self.summaries.entry(kind).or_default()
    }

    /// The best score of a run on the menu, kept here.
    fn best_of(&self, key: RushChoice) -> Option<f64> {
        let config = self.configs.get(&key)?;
        self.summaries
            .get(&RunKind::from(config.mode))?
            .best(config.variant.as_str())
    }

    fn stop_timers(&mut self) {
        self.generation.invalidate();
        self.timers.clear();
        self.locked = false;
        self.bonus = None;
    }

    /// `start`: a ladder from the database, then the clock.
    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.config() else {
            return;
        };
        self.stop_timers();
        let generation = self.generation.current();
        self.error = None;
        self.stage = Stage::Loading;
        cx.notify();
        let ladder = cx.global::<AppCore>().request(calls::LocalLadder {
            query: LocalLadderQuery {
                from: config.ladder.from as u32,
                to: config.ladder.to as u32,
                count: config.ladder.count as u32,
            },
        });
        cx.spawn(async move |this, cx| {
            let ladder = ladder.await;
            this.update(cx, |this, cx| {
                if !this.generation.is_current(generation) {
                    return;
                }
                let ladder = match ladder {
                    Ok(ladder) if ladder.len() >= 10 => ladder,
                    Ok(_) => {
                        this.error =
                            Some("The puzzle database is too small; download it again".into());
                        this.stage = Stage::Menu;
                        cx.notify();
                        return;
                    }
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failure("puzzle-rush", &cause));
                        this.stage = Stage::Menu;
                        cx.notify();
                        return;
                    }
                };
                this.ladder = ladder;
                this.index = 0;
                this.state = RushState::new(config);
                this.saved = None;
                this.warned = false;
                let now = Instant::now();
                this.started = Some(now);
                this.last_tick = Some(now);
                this.stage = Stage::Running;
                this.show_puzzle(cx);
                if config.duration_ms.is_some() {
                    this.run_clock(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn show_puzzle(&mut self, cx: &mut Context<Self>) {
        let Some(puzzle) = self.ladder.get(self.index).cloned() else {
            return;
        };
        self.board.update(cx, |board, cx| {
            board.start(puzzle, None, cx);
            board.set_frozen(false, cx);
        });
    }

    fn run_clock(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation.current();
        self.timers.push(crate::timer::every(
            crate::timer::TICK,
            cx,
            move |this, cx| {
                if !this.generation.is_current(generation) || this.stage != Stage::Running {
                    return false;
                }
                this.tick(cx);
                true
            },
        ));
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.charge(cx);
        cx.notify();
    }

    /// Takes the time gone since it was last taken off the clock, ending the run when it ran
    /// out; true once the run is over. A move or solve is charged first: it was scored against
    /// the last tick's clock, so a move made after time ran out still counted, and its combo
    /// bonus could put time back and keep the run going.
    fn charge(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let elapsed = self
            .last_tick
            .map_or(0., |last| (now - last).as_millis() as f64);
        self.last_tick = Some(now);
        self.state.tick(elapsed);
        let left = self.state.time_left_ms;
        if !self.warned && left.is_some_and(|left| left > 0. && left < 10_000.) {
            self.warned = true;
            crate::sound::play(crate::sound::Sound::LowTime, cx);
        }
        if self.over() {
            self.end_run(cx);
            return true;
        }
        false
    }

    /// A timed or survival run is going: a restart ends it.
    pub(crate) fn running(&self) -> bool {
        self.stage == Stage::Running
    }

    fn over(&self) -> bool {
        self.state.over.is_some()
    }

    fn on_move(&mut self, correct: bool, cx: &mut Context<Self>) {
        if self.stage != Stage::Running {
            return;
        }
        let Some(config) = self.config() else {
            return;
        };
        if self.charge(cx) {
            cx.notify();
            return;
        }
        if correct {
            let bonus = self.state.correct_move(config);
            if bonus > 0. {
                self.bonus = Some(bonus);
                let generation = self.generation.current();
                self.timers.push(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(BONUS_SHOWN).await;
                    this.update(cx, |this, cx| {
                        if this.generation.is_current(generation) {
                            this.bonus = None;
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
        } else {
            self.state.mistake(config);
        }
        if self.over() {
            self.end_run(cx);
        }
        cx.notify();
    }

    /// Score a solve, then the next puzzle after a pause.
    fn on_done(&mut self, cx: &mut Context<Self>) {
        if self.stage != Stage::Running || self.over() {
            return;
        }
        if self.charge(cx) {
            cx.notify();
            return;
        }
        let solved = self.board.read(cx).status() == PuzzleStatus::Solved;
        if solved && let Some(rating) = self.ladder.get(self.index).map(|p| p.rating) {
            self.state.puzzle_solved(rating);
        }
        self.locked = true;
        self.board
            .update(cx, |board, cx| board.set_frozen(true, cx));
        let generation = self.generation.current();
        let pause = if solved { AFTER_SOLVE } else { AFTER_MISS };
        self.timers.push(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            this.update(cx, |this, cx| {
                if !this.generation.is_current(generation) || this.stage != Stage::Running {
                    return;
                }
                this.locked = false;
                this.advance(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        if self.over() {
            return;
        }
        self.index += 1;
        if self.index >= self.ladder.len() {
            self.state.finish(RushEnd::Complete);
            self.end_run(cx);
            return;
        }
        self.show_puzzle(cx);
        cx.notify();
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        if self.locked {
            return;
        }
        if self.state.skip() {
            self.advance(cx);
        }
        cx.notify();
    }

    /// Stop, then save the score here.
    fn end_run(&mut self, cx: &mut Context<Self>) {
        if self.stage != Stage::Running {
            return;
        }
        self.stop_timers();
        let generation = self.generation.current();
        self.elapsed = self
            .started
            .map_or(Duration::ZERO, |started| started.elapsed());
        self.state.finish(RushEnd::Ended);
        self.stage = Stage::Over;
        self.board
            .update(cx, |board, cx| board.set_frozen(true, cx));
        let Some(config) = self.config() else {
            cx.notify();
            return;
        };
        let kind = RunKind::from(config.mode);
        let state = &self.state;
        let run = kchess_ui_app::runs::input(
            kind,
            config.variant.as_str(),
            state.score,
            [
                ("moves", state.moves.into()),
                ("mistakes", state.mistakes.into()),
                ("accuracy", state.accuracy().into()),
                ("maxCombo", state.max_combo.into()),
                ("highest", state.highest.into()),
                ("seconds", self.elapsed.as_secs_f64().round().into()),
            ],
        );
        self.records(kind).save(
            run,
            "rush",
            move |this: &mut Self| this.records(kind),
            move |this, saved, cx| {
                this.run_saved(generation, saved.map_err(|cause| cause.message), cx)
            },
            cx,
        );
        cx.notify();
    }

    /// The answer to saving the run of `generation` (its mode's records already keep its
    /// summary): the result or failure shown only while that run is still the one on screen. A
    /// late failure, logged by the records, showed in the next run.
    fn run_saved(
        &mut self,
        generation: Turn,
        saved: Result<RunSaved, String>,
        cx: &mut Context<Self>,
    ) {
        if !self.generation.is_current(generation) {
            return;
        }
        match saved {
            Ok(saved) => self.saved = Some(saved),
            Err(message) => self.error = Some(message),
        }
        cx.notify();
    }

    fn clock_text(ms: f64) -> String {
        format_run_clock(ms)
    }

    /// One of the runs to choose, with your best at it.
    fn render_choice(
        &self,
        key: RushChoice,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = key == self.choice;
        let best = self.best_of(key);
        v_flex()
            .id(SharedString::from(format!("rush-{}", key.as_str())))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(self.title_of(key))
            .aria_selected(chosen)
            .min_w(px(150.))
            .flex_1()
            .gap(space::XXS)
            .px(space::M)
            .py(space::S)
            .rounded(radii::BOX)
            .border_1()
            .text_size(font::BODY)
            .cursor_pointer()
            .when(chosen, |choice| {
                choice
                    .border_color(palette.primary)
                    .bg(tint(palette.primary, 12.))
            })
            .when(!chosen, |choice| {
                choice.border_color(palette.border).bg(palette.bg)
            })
            .when(self.stage == Stage::Menu, |choice| {
                choice.on_click(cx.listener(move |this, _, _, cx| {
                    this.choice = key;
                    cx.notify();
                }))
            })
            .child(
                h_flex()
                    .gap(space::S_NUDGE)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.title_of(key)),
                    )
                    .children(self.configs.get(&key).map(|config| {
                        widgets::info_tip(
                            SharedString::from(format!("rush-about-{}", key.as_str())),
                            config.rules.clone(),
                            palette,
                        )
                    })),
            )
            .children(best.map(|best| widgets::caption(format!("Best: {best}"), palette)))
    }

    /// Your recent runs of this kind.
    fn render_recent(&self, kind: RunKind, title: &str, palette: &Palette) -> Option<Div> {
        let mode = kind.as_str();
        let recent: Vec<RunRecord> = self
            .summaries
            .get(&kind)
            .and_then(Records::summary)
            .map(|summary| summary.recent.iter().take(6).cloned().collect())
            .unwrap_or_default();
        (!recent.is_empty()).then(|| {
            let cell = |text: String, width: f32| div().w(px(width)).child(text);
            v_flex()
                .gap(space::XS)
                .mt(space::M)
                .child(widgets::heading(
                    format!("Your recent {mode} runs"),
                    palette,
                ))
                .child(
                    h_flex()
                        .text_size(font::CAPTION)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(div().flex_1().child("WHEN"))
                        .child(cell("KIND".into(), 90.))
                        .child(cell("SCORE".into(), 60.))
                        .child(cell("ACCURACY".into(), 80.)),
                )
                .children(recent.iter().map(|run| {
                    let when =
                        crate::dates::local_format(run.played_at as f64, "%b %-d, %Y %-I:%M %p");
                    let variant = run.variant.as_str();
                    // Saved by KChess under its config's variant; any other word is shown as is.
                    let standard = RushVariant::from_key(variant) == Some(RushVariant::Standard);
                    h_flex()
                        .py(space::XS)
                        .text_size(font::BODY)
                        .border_t_1()
                        .border_color(palette.border)
                        .child(div().flex_1().child(when))
                        .child(cell(
                            if standard {
                                title.to_string()
                            } else {
                                variant.to_string()
                            },
                            90.,
                        ))
                        .child(cell(run.score.to_string(), 60.))
                        .child(cell(
                            kchess_ui_app::runs::number(run, "accuracy")
                                .map_or_else(|| "—".into(), |accuracy| format!("{accuracy}%")),
                            80.,
                        ))
                }))
        })
    }

    /// The run under way: its clock and score, the combo and strikes, the puzzle, Skip and
    /// End run.
    fn with_running<E: ParentElement>(
        &self,
        mut panel: E,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        let config = self.config();
        let state = &self.state;
        let combo_on = config.is_some_and(|config| config.combo);
        let left = state.time_left_ms;
        let low = left.is_some_and(|left| left < 10_000.);
        let hud = h_flex()
            .justify_between()
            .items_end()
            .children(left.map(|left| {
                crate::widgets::timer(Self::clock_text(left), px(32.)).text_color(if low {
                    palette.error
                } else {
                    palette.highlighted
                })
            }))
            .child(
                h_flex()
                    .gap(space::S)
                    .items_baseline()
                    .child(
                        div()
                            .text_size(font::DISPLAY)
                            .font_weight(FontWeight::MEDIUM)
                            .child(state.score.to_string()),
                    )
                    .child(div().text_color(palette.text_muted).child("solved")),
            );
        let combo = combo_on.then(|| {
            let progress = combo_progress(state.combo);
            v_flex()
                .gap(space::XS)
                .child(
                    h_flex()
                        .justify_between()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child("Combo")
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(state.combo.to_string()),
                        ),
                )
                .child(widgets::progress_bar(
                    "rush-progress",
                    Some(progress as f32),
                    palette,
                ))
        });
        let strikes = config
            .and_then(|config| config.strikes)
            .filter(|strikes| *strikes > 1.)
            .map(|strikes| strikes_row(strikes, state.mistakes, palette));
        let rating = self
            .ladder
            .get(self.index)
            .map(|p| p.rating)
            .unwrap_or_default();
        let skips = state.skips_left;
        panel = panel
            .child(hud)
            .children(combo)
            .children(strikes)
            .child(widgets::hint(
                format!("Puzzle {} · rating {rating}", self.index + 1),
                palette,
            ))
            .child(
                h_flex()
                    .gap(space::S)
                    .when(config.is_some_and(|config| config.skips > 0.), |row| {
                        row.child(
                            Button::new("rush-skip")
                                .outline()
                                .icon(icon("skip-forward"))
                                .label(format!("Skip ({skips})"))
                                .disabled(skips <= 0. || self.locked)
                                .on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
                        )
                    })
                    .child(
                        Button::new("rush-end")
                            .outline()
                            .icon(icon("flag"))
                            .label("End run")
                            .on_click(cx.listener(|this, _, _, cx| this.end_run(cx))),
                    ),
            );
        panel
    }

    /// The run over: why, whether it is saved or your best, its figures, and Play again.
    fn with_result<E: ParentElement>(
        &self,
        mut panel: E,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        let config = self.config();
        let state = &self.state;
        let combo_on = config.is_some_and(|config| config.combo);
        let best = self.saved.as_ref().is_some_and(|saved| saved.is_best);
        let over = match state.over {
            Some(RushEnd::Time) => "Time's up".to_string(),
            Some(RushEnd::Strikes) if config.and_then(|config| config.strikes) == Some(1.) => {
                "Streak over".into()
            }
            Some(RushEnd::Strikes) => "Out of strikes".into(),
            Some(RushEnd::Complete) => "Every puzzle cleared".into(),
            Some(RushEnd::Ended) | None => "Run ended".into(),
        };
        let detail = if best {
            "New personal best".to_string()
        } else if self.saved.is_some() {
            "Saved on this computer".into()
        } else if let Some(error) = &self.error {
            format!("Not saved: {error}")
        } else {
            "Saving…".into()
        };
        let accuracy = state.accuracy();
        let highest = state.highest;
        panel =
            panel
                .child(
                    widgets::StatusBanner::new(
                        if best { Tone::Win } else { Tone::Plain },
                        if best { icon("trophy") } else { icon("flag") },
                        over.into(),
                    )
                    .announce()
                    .enter()
                    .detail(detail.into()),
                )
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::M)
                        .child(result_figure("Score", state.score.to_string(), palette))
                        .child(result_figure("Moves", state.moves.to_string(), palette))
                        .child(result_figure("Accuracy", format!("{accuracy}%"), palette))
                        .when(combo_on, |row| {
                            row.child(result_figure(
                                "Best combo",
                                state.max_combo.to_string(),
                                palette,
                            ))
                        })
                        .child(result_figure(
                            "Hardest solved",
                            if highest > 0. {
                                highest.to_string()
                            } else {
                                "—".into()
                            },
                            palette,
                        ))
                        .child(result_figure(
                            "Time",
                            Self::clock_text(self.elapsed.as_millis() as f64),
                            palette,
                        )),
                )
                .child(
                    h_flex()
                        .gap(space::S)
                        .child(
                            Button::new("rush-again")
                                .primary()
                                .icon(icon("rotate-ccw"))
                                .label("Play again")
                                .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                        )
                        .child(Button::new("rush-back").outline().label("Back").on_click(
                            cx.listener(|this, _, _, cx| this.act(RushAction::Back, cx)),
                        )),
                );
        panel
    }

    fn render_menu(
        &self,
        storm: AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let config = self.config();
        let db_ready = cx
            .global::<crate::puzzle_db::PuzzleDbHandle>()
            .0
            .read(cx)
            .installed(cx);
        let choices = h_flex().flex_wrap().gap(space::S).children(
            self.choices
                .iter()
                .map(|key| self.render_choice(*key, palette, cx)),
        );
        let kind = config.map_or(RunKind::Storm, |config| RunKind::from(config.mode));
        let title = config
            .map(|config| config.title.clone())
            .unwrap_or_default();
        let recent_table = self.render_recent(kind, &title, palette);
        let play = widgets::card(palette)
            .flex_1()
            .min_w(px(320.))
            .gap(space::M)
            .child(widgets::heading("Play a run", palette))
            .child(choices)
            .child(
                div()
                    .text_size(font::BODY)
                    .line_height(relative(1.55))
                    .text_color(palette.toned)
                    .child(
                        config
                            .map(|config| config.rules.clone())
                            .unwrap_or_default(),
                    ),
            )
            .children(self.error.clone().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .child(
                h_flex().child(
                    Button::new("rush-start")
                        .primary()
                        .large()
                        .icon(icon("play"))
                        .label(format!("Start {title}"))
                        .loading(self.stage == Stage::Loading)
                        .disabled(!db_ready || self.stage == Stage::Loading)
                        .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                ),
            )
            .when(!db_ready, |card| {
                card.child(crate::puzzle_db::card(false, cx, palette))
            })
            .children(recent_table);
        let stacked = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        div()
            .id("puzzle-rush")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .child(
                if stacked {
                    v_flex()
                } else {
                    h_flex().items_start()
                }
                .gap(space::XL)
                .px(kchess_ui_nav::play_layout::side_padding(window))
                .pt(space::XL)
                .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                .child(play)
                .child(div().flex_1().min_w(px(300.)).child(storm)),
            )
            .into_any_element()
    }

    fn render_run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let config = self.config();
        let (board_size, panel_height) = self
            .layout
            .board_and_panel(self.board.read(cx).around(), window);
        let board_column = div()
            .relative()
            .w(board_size)
            .flex_none()
            .child(self.board.clone())
            .children(self.bonus.map(|bonus| {
                div()
                    .absolute()
                    .top(px(12.))
                    .right(px(12.))
                    .px(space::M)
                    .py(space::XS)
                    .rounded_full()
                    .bg(palette.primary)
                    .text_color(palette.inverted)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("+{}s", bonus / 1000.))
            }));
        let title = config
            .map(|config| config.title.clone())
            .unwrap_or_default();
        let panel = widgets::side_panel(palette)
            .id("rush-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(widgets::heading(title, palette));
        let panel = if self.stage == Stage::Running {
            self.with_running(panel, palette, cx)
        } else {
            self.with_result(panel, palette, cx)
        };
        self.layout
            .render("puzzle-rush-run", board_column, panel, window, cx)
            .into_any_element()
    }

    /// The menu (with Lichess's Storm results beside it), or the run.
    fn render_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = *cx.global::<Palette>();
        match self.stage {
            Stage::Menu | Stage::Loading => {
                let storm = PuzzleStats::storm_panel(&self.stats, cx, &palette);
                self.render_menu(storm, window, cx, &palette)
            }
            Stage::Running | Stage::Over => self.render_run(window, cx, &palette),
        }
    }

    /// The buttons shown now that would do something.
    pub(crate) fn actions(&self, cx: &App) -> Vec<RushAction> {
        match self.stage {
            Stage::Menu => {
                let ready = cx
                    .global::<crate::puzzle_db::PuzzleDbHandle>()
                    .0
                    .read(cx)
                    .installed(cx);
                if ready {
                    vec![RushAction::Start]
                } else {
                    Vec::new()
                }
            }
            Stage::Loading => Vec::new(),
            Stage::Running => {
                let skips = self.config().map_or(0., |config| config.skips);
                let left = self.state.skips_left;
                let mut actions = Vec::new();
                if skips > 0. && left > 0. && !self.locked {
                    actions.push(RushAction::Skip);
                }
                actions.push(RushAction::End);
                actions
            }
            Stage::Over => vec![RushAction::Again, RushAction::Back],
        }
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: RushAction, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            RushAction::Start | RushAction::Again => self.start(cx),
            RushAction::Skip => self.skip(cx),
            RushAction::End => self.end_run(cx),
            RushAction::Back => {
                self.stage = Stage::Menu;
                cx.notify();
            }
        }
    }

    /// Leaving the tab ends a run, as unmounting it does.
    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        if self.stage == Stage::Running {
            self.end_run(cx);
        }
    }
}

/// The strikes used and left.
fn strikes_row(strikes: f64, mistakes: f64, palette: &Palette) -> Div {
    let (strikes, used) = (strikes as u64, mistakes as u64);
    h_flex()
        .gap(space::S)
        .children((0..strikes).map(|slot| {
            if slot < used {
                icon("circle-x")
                    .size(icon_size::LARGE)
                    .text_color(palette.error)
            } else {
                icon("circle")
                    .size(icon_size::LARGE)
                    .text_color(palette.text_muted)
            }
        }))
        .child(widgets::caption("strikes", palette))
}

/// One of the finished run's figures, its label over its value.
fn result_figure(label: &str, value: String, palette: &Palette) -> Div {
    v_flex()
        .min_w(px(100.))
        .child(widgets::caption(label.to_string(), palette))
        .child(
            div()
                .text_size(font::HEADING)
                .font_weight(FontWeight::MEDIUM)
                .child(value),
        )
}

impl Render for PuzzleRush {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_stage(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use kchess_contracts::types::RunKind;
    use kchess_domain::training::rush::{RushChoice, RushEnd, RushState};
    use kchess_ui_app::runs::Records;

    /// Saving a finished run failed after the next run had begun: the failure showed in it.
    #[gpui_kit::test]
    fn an_earlier_runs_failed_save_stays_out_of_the_next(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let (late, current) = app.with_window(|window, cx| {
            let stats = cx.new(|cx| super::super::stats::PuzzleStats::new(Vec::new(), window, cx));
            let rush = cx.new(|cx| super::PuzzleRush::new(stats, window, cx));
            rush.update(cx, |rush, cx| {
                let earlier = rush.generation.start();
                let latest = rush.generation.start();
                rush.run_saved(earlier, Err("The disk is full".into()), cx);
                let late = rush.error.clone();
                rush.run_saved(latest, Err("The disk is full".into()), cx);
                (late, rush.error.clone())
            })
        });
        assert_eq!(late, None);
        assert_eq!(current.as_deref(), Some("The disk is full"));
    }

    /// Starting a run asks the core for a ladder; when the database cannot give one the menu
    /// stays and shows why, instead of the start doing nothing.
    #[gpui_kit::test]
    fn a_start_without_a_ladder_shows_why(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let rush = app.with_window(|window, cx| {
            let stats = cx.new(|cx| super::super::stats::PuzzleStats::new(Vec::new(), window, cx));
            let rush = cx.new(|cx| super::PuzzleRush::new(stats, window, cx));
            rush.update(cx, |rush, cx| rush.start(cx));
            rush
        });
        app.wait_for("the failure shown", |_, cx| rush.read(cx).error.is_some());
        let (stage, running) = app.with_window(|_, cx| {
            let rush = rush.read(cx);
            (rush.stage == super::Stage::Menu, rush.running())
        });
        assert!(stage && !running);
    }

    /// A run's best score is its mode's, for its variant; a run ended early is over and saved.
    #[gpui_kit::test]
    fn a_runs_best_is_its_modes_and_an_ended_run_is_over(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let (best, unknown, stage) = app.with_window(|window, cx| {
            let stats = cx.new(|cx| super::super::stats::PuzzleStats::new(Vec::new(), window, cx));
            let rush = cx.new(|cx| super::PuzzleRush::new(stats, window, cx));
            rush.update(cx, |rush, cx| {
                let config = &rush.configs[&RushChoice::Storm];
                let summary = serde_json::json!({
                    "kind": config.mode,
                    "best": { config.variant.as_str(): { "score": 9.0, "playedAt": 0 } },
                    "recent": [],
                    "total": 1,
                });
                rush.summaries.insert(
                    RunKind::from(config.mode),
                    Records::new(Some(serde_json::from_value(summary).expect("a summary"))),
                );
                rush.stage = super::Stage::Running;
                rush.end_run(cx);
                (
                    rush.best_of(RushChoice::Storm),
                    // No run of its kind is saved.
                    rush.best_of(RushChoice::ThreeMinutes),
                    rush.stage == super::Stage::Over,
                )
            })
        });
        assert_eq!((best, unknown, stage), (Some(9.0), None, true));
    }

    /// A move made after the clock ran out, before the next tick took the time off, scores
    /// nothing and ends the run: it once counted, and its combo bonus could keep the run going.
    #[gpui_kit::test]
    fn a_move_after_the_clock_ran_out_ends_the_run(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let (moves, left, over, stage) = app.with_window(|window, cx| {
            let stats = cx.new(|cx| super::super::stats::PuzzleStats::new(Vec::new(), window, cx));
            let rush = cx.new(|cx| super::PuzzleRush::new(stats, window, cx));
            rush.update(cx, |rush, cx| {
                rush.choice = RushChoice::Storm;
                rush.state = RushState::new(&rush.configs[&RushChoice::Storm]);
                rush.state.time_left_ms = Some(50.);
                rush.stage = super::Stage::Running;
                rush.last_tick =
                    Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
                rush.on_move(true, cx);
                (
                    rush.state.moves,
                    rush.state.time_left_ms,
                    rush.state.over,
                    rush.stage == super::Stage::Over,
                )
            })
        });
        assert_eq!(moves, 0.);
        assert_eq!(left, Some(0.));
        assert_eq!(over, Some(RushEnd::Time));
        assert!(stage);
    }

    #[test]
    fn a_storm_run_follows_the_rules() {
        let (configs, choices) = super::runs();
        assert_eq!(choices[0], RushChoice::Storm);
        let config = &configs[&RushChoice::Storm];
        let mut state = RushState::new(config);
        assert_eq!(state.time_left_ms, Some(180_000.));
        state.mistake(config);
        assert_eq!(state.time_left_ms, Some(170_000.));
        state.tick(170_000.);
        assert_eq!(state.over, Some(RushEnd::Time));
    }

    /// Storm, Streak and Rush over a scripted core, in the page as the shell shows it.
    mod page {
        use std::time::Duration;

        use kchess_contracts::calls;
        use kchess_contracts::types::{Puzzle, RunKind, RunSaved, RunSummary};
        use serde_json::json;

        use super::super::{PuzzleRush, RushAction, Stage};
        use crate::tests::{Page, args, database, mate_in_one, open};
        use crate::{Action, Tab};

        fn summary(kind: RunKind, best: f64) -> RunSummary {
            serde_json::from_value(json!({
                "kind": kind, "best": { "standard": { "score": best, "playedAt": 0 } },
                "recent": [{ "kind": kind, "variant": "standard", "score": best,
                             "playedAt": 1_700_000_000_000_i64, "id": 1, "detail": { "accuracy": 90 } }],
                "total": 1,
            }))
            .expect("a summary")
        }

        /// The ladder: `count` mates in one, rising in rating.
        fn ladder(count: usize) -> Vec<Puzzle> {
            (0..count)
                .map(|rung| {
                    let mut puzzle = mate_in_one(&format!("Rung{rung:02}"));
                    puzzle.rating = 1000. + 100. * rung as f64;
                    puzzle
                })
                .collect()
        }

        /// The Rush tab with the database downloaded, best scores kept and runs saved.
        fn rush(cx: &mut gpui_kit::TestAppContext, rungs: usize) -> Page {
            open(cx, Tab::Rush, |core| {
                core.answer::<calls::PuzzleDbStatus>(database(true))
                    .answer::<calls::LocalLadder>(ladder(rungs))
                    .on::<calls::RunSummary>(|call| Ok(summary(call.kind, 7.)))
                    .on::<calls::SaveRun>(|call| {
                        Ok(RunSaved {
                            summary: summary(call.run.kind, call.run.score),
                            is_best: call.run.score > 7.,
                        })
                    });
            })
        }

        impl Page {
            fn run<R>(&mut self, read: impl FnOnce(&PuzzleRush) -> R) -> R {
                let rush = self.read(|page| page.rush.clone().expect("Rush"));
                self.read_with(|_, cx| read(rush.read(cx)))
            }

            fn rush_actions(&mut self) -> Vec<Action> {
                use kchess_ui_nav::page::PageView as _;
                self.read_with(|page, cx| page.actions(cx))
            }
        }

        /// Without the database a run cannot start: its card offers the download.
        #[gpui_kit::test]
        fn a_run_waits_for_the_database(cx: &mut gpui_kit::TestAppContext) {
            let mut page = open(cx, Tab::Rush, |core| {
                core.on::<calls::RunSummary>(|call| Ok(summary(call.kind, 7.)));
            });
            assert!(page.shows("db-install"));
            assert!(!page.enabled("rush-start"));
            assert!(page.rush_actions().is_empty());
            assert!(page.shows("storm-connect"));
        }

        /// A Streak: each solve brings the next, harder puzzle; the one skip is spent; the
        /// first mistake ends the run, which is saved; Play again and Back.
        #[gpui_kit::test]
        fn a_streak_is_played_to_its_first_mistake(cx: &mut gpui_kit::TestAppContext) {
            let mut page = rush(cx, 12);
            assert_eq!(page.label("rush-storm").as_deref(), Some("Storm"));
            page.click("rush-streak");
            assert_eq!(page.label("rush-start").as_deref(), Some("Start Streak"));
            assert_eq!(page.rush_actions(), [Action::Rush(RushAction::Start)]);
            page.click("rush-start");
            assert_eq!(
                args::<calls::LocalLadder>(&page),
                [json!({ "from": 600, "to": 2700, "count": 100 })]
            );
            assert!(page.run(|rush| rush.stage == Stage::Running));
            assert_eq!(
                page.rush_actions(),
                [
                    Action::Rush(RushAction::Skip),
                    Action::Rush(RushAction::End)
                ]
            );
            page.play("h5f7");
            assert_eq!(page.run(|rush| rush.state.score), 1.);
            page.wait(Duration::from_millis(300));
            assert_eq!(page.run(|rush| rush.index), 1);
            page.click("rush-skip");
            assert_eq!(page.run(|rush| rush.index), 2);
            assert!(!page.enabled("rush-skip"));
            page.play("h5h7");
            assert!(page.run(|rush| rush.stage == Stage::Over));
            assert!(page.shows_label("Streak over"));
            let saved = page.script.calls::<calls::SaveRun>();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0][0]["kind"], "streak");
            assert_eq!(saved[0][0]["score"], 1.0);
            assert_eq!(
                page.rush_actions(),
                [
                    Action::Rush(RushAction::Again),
                    Action::Rush(RushAction::Back)
                ]
            );
            // Return plays again, as Play again does.
            page.update(|page, window, cx| window.focus(&page.focus, cx));
            page.press("enter");
            assert!(page.run(|rush| rush.stage == Stage::Running && rush.index == 0));
            page.click("rush-end");
            assert!(page.run(|rush| rush.stage == Stage::Over));
            page.click("rush-back");
            assert!(page.run(|rush| rush.stage == Stage::Menu));
        }

        /// Survival has three strikes: a mistake moves on to the next puzzle after a pause.
        #[gpui_kit::test]
        fn a_mistake_in_survival_is_a_strike(cx: &mut gpui_kit::TestAppContext) {
            let mut page = rush(cx, 12);
            page.click("rush-survival");
            page.on_page(|page, _, cx| page.act(Action::Rush(RushAction::Start), cx));
            page.play("h5h7");
            assert_eq!(page.run(|rush| rush.state.mistakes), 1.);
            assert!(page.run(|rush| rush.stage == Stage::Running));
            page.wait(Duration::from_millis(800));
            assert_eq!(page.run(|rush| rush.index), 1);
            // Clearing the last of the ladder ends the run.
            for _ in 1..12 {
                page.play("h5f7");
                page.wait(Duration::from_millis(300));
            }
            assert!(page.run(|rush| rush.stage == Stage::Over));
            assert!(page.shows_label("Every puzzle cleared"));
            assert_eq!(page.run(|rush| rush.state.score), 11.);
        }

        /// A database too small for a ladder: the menu stays and says why.
        #[gpui_kit::test]
        fn a_ladder_too_short_is_said(cx: &mut gpui_kit::TestAppContext) {
            let mut page = rush(cx, 3);
            page.click("rush-start");
            assert!(page.run(|rush| rush.stage == Stage::Menu));
            assert_eq!(
                page.run(|rush| rush.error.clone()).as_deref(),
                Some("The puzzle database is too small; download it again")
            );
        }
    }
}
