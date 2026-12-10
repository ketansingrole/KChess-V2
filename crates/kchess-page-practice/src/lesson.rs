//! One course of Practice → Lessons or Endgames: its chapters, each a few steps to read, follow,
//! walk or solve, against scripted replies or Stockfish. A finished chapter is saved as a
//! `lesson` run.

use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{RunKind, RunSummary};
use kchess_domain::training::lessons::{self, Goal, Reason, Status};
use kchess_ui_app::runs::Records;
use shakmaty::Color;

use super::courses::{Chapter, Course, Step, TrainerEvent, finished};
use super::endgame_board::{
    Play, PlaysOut, Shown, board_column, engine_error, engine_missing, flip_button, hint_button,
    last_move, takeback_button, taken_back, voice_bar,
};
use super::engine_move::{EngineMove, HasEngine};
use super::run::{self, TrainingItem};
use crate::board::{Arrow, BoardState, Circle};
use crate::theme::{Palette, radii};
use crate::voice::moves::{Offer, Said, Turn, VoiceMoves, offered_grammar};
use crate::widgets::{self, Tone};
use kchess_domain::training::endgames::san_from;
use kchess_domain::voice::PuzzleCommand;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{LAYOUT_GAP, PANEL_MAX, PANEL_MIN};

/// The chapters' column beside the board, and the page width below which it goes under it.
const CHAPTERS_WIDTH: Pixels = px(250.);
/// A scripted reply comes after a beat.
const REPLY: Duration = Duration::from_millis(450);

/// What a finished step's reason reads as.
fn reason_title(reason: Reason) -> kchess_ui::text::Message {
    match reason {
        Reason::Read => kchess_ui::text::Message::verbatim(""),
        Reason::LineDone => text::practice::WELL_DONE,
        Reason::Visited => text::practice::EVERY_SQUARE_REACHED,
        Reason::Checkmate => text::practice::CHECKMATE,
        Reason::Mated => text::practice::YOU_WERE_CHECKMATED,
        Reason::Stalemate => text::practice::STALEMATE,
        Reason::Insufficient => text::practice::INSUFFICIENT_MATERIAL,
        Reason::Repetition => text::practice::THREEFOLD_REPETITION,
        Reason::FiftyMoves => text::practice::FIFTY_MOVE_RULE,
        Reason::Promoted => text::practice::PROMOTED_THE_REST_IS_TECHNIQUE,
        Reason::BareKing => text::practice::ONLY_A_BARE_KING_IS_LEFT,
        Reason::Reached => text::practice::KEY_SQUARE_REACHED,
        Reason::Confined => text::practice::THE_KING_IS_BOXED_IN,
        Reason::Held => text::practice::DRAW_HELD,
        Reason::OutOfMoves => text::practice::OUT_OF_MOVES,
        Reason::MaterialLost => text::practice::MATERIAL_LOST,
        Reason::Lost => text::practice::THE_POSITION_SLIPPED_AWAY,
    }
}

/// How a finished step ended; a draw held by a drawing rule says so.
fn outcome(status: &Status) -> String {
    let Some(reason) = status.reason.filter(|_| status.over) else {
        return String::new();
    };
    let held = status.success == Some(true);
    match reason {
        Reason::Stalemate if held => text::practice::DRAW_HELD_BY_STALEMATE,
        Reason::Insufficient if held => text::practice::DRAW_HELD_BY_INSUFFICIENT_MATERIAL,
        Reason::Repetition if held => text::practice::DRAW_HELD_BY_THREEFOLD_REPETITION,
        Reason::FiftyMoves if held => text::practice::DRAW_HELD_BY_THE_FIFTY_MOVE_RULE,
        _ => reason_title(reason),
    }
    .to_string()
}

/// What the step asks, while it is yours to play.
fn goal(task: &lessons::Task, side: &str) -> String {
    let moves = |within: u32| text::practice::moves_count(text::Count::of(f64::from(within)));
    match task {
        lessons::Task::Read => String::new(),
        lessons::Task::Line { .. } => text::practice::find_the_best_move_for(side),
        lessons::Task::Mate { within: 1 } => text::practice::CHECKMATE_IN_ONE_MOVE.into(),
        lessons::Task::Mate { within } => text::practice::checkmate_in_moves(within),
        lessons::Task::Visit { within, .. } => {
            text::practice::land_on_every_marked_square_within(moves(*within))
        }
        lessons::Task::Play { goal, within, .. } => {
            let moves = moves(*within);
            match goal {
                Goal::Mate => text::practice::checkmate_the_engine_within(&moves),
                Goal::Win => text::practice::win_against_the_engine_within(&moves),
                Goal::Draw => text::practice::hold_the_draw_for(&moves),
                Goal::Reach => text::practice::bring_your_king_to_a_marked(&moves),
                Goal::Confine => text::practice::box_the_king_into_the_marked(&moves),
            }
        }
    }
}

/// Where a step stands when its position cannot be read: nothing to play, nothing over.
fn unreadable() -> Status {
    Status {
        over: false,
        success: None,
        reason: None,
        player: "",
        turn: "",
        fen: String::new(),
        check: false,
        played: 0,
        limit: None,
        reply: None,
        engine: false,
        targets: Vec::new(),
    }
}

/// A logged lesson rule that failed.
fn warn(cause: &str) {
    crate::log::write(Level::Warn, "lesson", cause);
}

/// A lesson's actions, as its buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LessonAction {
    Back,
    Hint,
    TakeBack,
    Flip,
    Retry,
    Previous,
    Next,
    NextChapter,
}

pub struct Lesson {
    /// The scroll of the list inside it, kept to the list (`widgets::nested_scroll`).
    list_scroll: widgets::NestedScroll,
    course: Course,
    records: Records,
    chapter: usize,
    step: usize,
    moves: Vec<String>,
    hint: Option<String>,
    wrong: bool,
    flipped: bool,
    /// The chapter already saved as finished, so it is saved once.
    saved: Option<String>,
    reply: Option<Task<()>>,
    engine: EngineMove,
    /// The board, the move box, and voice: spoken moves, and the lesson's buttons said aloud.
    play: Play,
}

impl EventEmitter<TrainerEvent> for Lesson {}

impl HasEngine for Lesson {
    fn engine(&mut self) -> &mut EngineMove {
        &mut self.engine
    }
}

impl PlaysOut for Lesson {
    fn voice_moves(&mut self) -> &mut VoiceMoves {
        &mut self.play.voice
    }

    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.your_turn() {
            self.redraw(cx);
            return;
        }
        self.hint = None;
        let step = self.step();
        let played = match lessons::try_move(&step.fen, &step.task, &self.moves, uci) {
            Ok(verdict) => verdict.uci.filter(|_| verdict.accepted),
            Err(cause) => {
                warn(&cause);
                None
            }
        };
        match played {
            Some(played) => {
                self.wrong = false;
                self.play(played, cx);
            }
            _ => {
                self.wrong = true;
                // The move goes back.
                self.redraw(cx);
                self.play.board.update(cx, |board, cx| board.undo_move(cx));
            }
        }
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let setup = self.setup();
        if let Some(uci) = self.play.move_box.take_at(&setup, window, cx) {
            self.on_move(&uci, cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let status = self.status();
        let before = last_move(&self.moves, |earlier| self.status_after(earlier).fen);
        let shown = Shown {
            fen: &status.fen,
            last: before.as_ref().map(|(fen, last)| (fen.as_str(), *last)),
            player: self.player(),
            flipped: self.flipped,
            your_turn: self.your_turn(),
            hint: self.hint.as_deref(),
            // The pieces show while there is nothing to play, and once the step is over.
            reveal: status.over || !self.playable(),
        };
        let marks = |state: &mut BoardState| {
            // The squares a visit still waits for.
            for target in &status.targets {
                if let Ok(square) = target.parse() {
                    state.circles.push(Circle::green(square));
                }
            }
            for shape in &self.step().shapes {
                let Ok(orig) = shape.orig.parse() else {
                    continue;
                };
                match shape.dest.as_deref().map(str::parse) {
                    Some(Ok(dest)) => state.arrows.push(Arrow::brush(&shape.brush, orig, dest)),
                    _ => state.circles.push(Circle::brush(&shape.brush, orig)),
                }
            }
        };
        let Some(state) = shown.state(marks, cx) else {
            return;
        };
        self.play
            .board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = self.setup();
        let idle = if !self.playable() {
            Some(text::practice::SAY_NEXT_FOR_THE_NEXT_STEP)
        } else if self.status().over {
            Some(text::practice::SAY_NEXT_OR_RETRY)
        } else {
            None
        };
        let turn = Turn {
            taking: self.your_turn(),
            idle: idle.map(kchess_ui::text::Message::as_str),
            immediate: false,
        };
        let offers = self.voice_offers();
        let Some(said) = self
            .play
            .voice
            .hear_offered(event, &setup, turn, &offers, cx)
        else {
            return;
        };
        match said {
            Said::Play(uci) => self.on_move(&uci, cx),
            Said::Command(PuzzleCommand::Next) => self.next(cx),
            Said::Command(PuzzleCommand::Retry) => self.act(LessonAction::Retry, cx),
            Said::Command(PuzzleCommand::Hint) => self.act(LessonAction::Hint, cx),
            Said::Command(PuzzleCommand::Back) => self.act(LessonAction::Previous, cx),
            Said::Command(PuzzleCommand::ShowMove | PuzzleCommand::RestartLine) | Said::Nothing => {
            }
        }
        cx.notify();
    }
}

impl Lesson {
    pub(crate) fn new(
        course: Course,
        summary: Option<RunSummary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Lesson {
        let play = Play::new(window, cx);
        // The first chapter not yet finished.
        let chapter = course
            .chapters
            .iter()
            .position(|chapter| !finished(summary.as_ref(), &chapter.id))
            .unwrap_or(0);
        let mut lesson = Lesson {
            list_scroll: widgets::NestedScroll::new(),
            course,
            records: Records::new(summary),
            chapter,
            step: 0,
            moves: Vec::new(),
            hint: None,
            wrong: false,
            flipped: false,
            saved: None,
            reply: None,
            engine: EngineMove::default(),
            play,
        };
        EngineMove::check(cx);
        lesson.moved(cx);
        lesson
    }

    pub(crate) fn course_id(&self) -> &str {
        &self.course.id
    }

    fn chapter(&self) -> &Chapter {
        &self.course.chapters[self.chapter]
    }

    fn step(&self) -> &Step {
        &self.chapter().steps[self.step]
    }

    fn last_step(&self) -> bool {
        self.step + 1 == self.chapter().steps.len()
    }

    /// Where the step stands after `moves`.
    fn status_after(&self, moves: &[String]) -> Status {
        let step = self.step();
        lessons::status(&step.fen, &step.task, moves).unwrap_or_else(|cause| {
            warn(&cause);
            unreadable()
        })
    }

    fn status(&self) -> Status {
        self.status_after(&self.moves)
    }

    fn playable(&self) -> bool {
        self.step().task != lessons::Task::Read
    }

    /// The position moves are typed and said at.
    fn setup(&self) -> kchess_domain::variant::Setup {
        kchess_domain::variant::Setup::standard_at(self.status().fen)
    }

    fn your_turn(&self) -> bool {
        let status = self.status();
        self.playable() && !status.over && status.turn == status.player
    }

    /// The side the step is played for. A reading faces the side its chapter's exercises are
    /// played for, not whoever is to move in it: a mate shown is Black's move, yet White gave it.
    fn player(&self) -> Color {
        let steps = &self.chapter().steps;
        let played = if matches!(self.step().task, lessons::Task::Read) {
            let (before, after) = steps.split_at(self.step);
            after
                .iter()
                .chain(before.iter().rev())
                .find(|step| !matches!(step.task, lessons::Task::Read))
        } else {
            None
        };
        let status = match played {
            Some(step) => lessons::status(&step.fen, &step.task, &[] as &[String]).ok(),
            None => Some(self.status()),
        };
        status
            .and_then(|status| kchess_domain::color::from_name(status.player))
            .unwrap_or(Color::White)
    }

    /// What Return goes on to: the next step or chapter, once this step is read or passed.
    pub(crate) fn next_on_return(&self) -> Option<LessonAction> {
        let status = self.status();
        let passed = !self.playable() || (status.over && status.success == Some(true));
        let actions = self.actions();
        [LessonAction::Next, LessonAction::NextChapter]
            .into_iter()
            .find(|next| passed && actions.contains(next))
    }

    /// What the lesson's buttons can do now.
    pub(crate) fn actions(&self) -> Vec<LessonAction> {
        let thinking = self.engine.thinking;
        let mut actions = vec![LessonAction::Back];
        if self.playable() {
            if self.your_turn() && !thinking {
                actions.push(LessonAction::Hint);
            }
            if matches!(self.step().task, lessons::Task::Play { .. })
                && !self.moves.is_empty()
                && !thinking
            {
                actions.push(LessonAction::TakeBack);
            }
            actions.push(LessonAction::Flip);
            if !self.moves.is_empty() {
                actions.push(LessonAction::Retry);
            }
        }
        if self.step > 0 {
            actions.push(LessonAction::Previous);
        }
        if !self.last_step() {
            actions.push(LessonAction::Next);
        } else if self.chapter + 1 < self.course.chapters.len() {
            actions.push(LessonAction::NextChapter);
        }
        actions
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: LessonAction, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        match action {
            LessonAction::Back => self.back(cx),
            LessonAction::Hint => self.show_hint(cx),
            LessonAction::TakeBack => self.takeback(cx),
            LessonAction::Flip => self.flip(cx),
            LessonAction::Retry => self.open_step(self.step, self.chapter, cx),
            LessonAction::Previous => self.open_step(self.step - 1, self.chapter, cx),
            LessonAction::Next | LessonAction::NextChapter => self.next(cx),
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.engine.cancel(cx);
        self.reply = None;
        cx.emit(TrainerEvent::Back);
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.redraw(cx);
    }

    fn open_step(&mut self, index: usize, chapter: usize, cx: &mut Context<Self>) {
        self.engine.cancel(cx);
        self.reply = None;
        if chapter != self.chapter {
            self.saved = None;
        }
        self.chapter = chapter;
        self.step = index;
        self.moves.clear();
        self.hint = None;
        self.wrong = false;
        self.flipped = false;
        self.moved(cx);
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        if !self.last_step() {
            return self.open_step(self.step + 1, self.chapter, cx);
        }
        if self.chapter + 1 < self.course.chapters.len() {
            self.open_step(0, self.chapter + 1, cx);
        }
    }

    fn play(&mut self, uci: String, cx: &mut Context<Self>) {
        self.moves.push(uci);
        let sans = san_from(&self.step().fen, &self.moves);
        crate::sound::move_sound(sans.last().map_or("", String::as_str), cx);
        self.moved(cx);
    }

    /// After every change of the moves: the reply, the chapter's record, the board.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.respond(cx);
        self.save(cx);
        self.redraw(cx);
    }

    /// Voice listens while the step waits on you: your move, or a step read or over.
    fn voice_listening(&self) -> bool {
        self.your_turn() || self.status().over || !self.playable()
    }

    /// The lesson's buttons voice can press: Next, Retry and Hint (on a step to play), and the
    /// previous step (“back”).
    fn voice_offers(&self) -> Vec<Offer> {
        let actions = self.actions();
        let has = |action| actions.contains(&action);
        let mut offers = vec![Offer::new(
            PuzzleCommand::Next,
            has(LessonAction::Next) || has(LessonAction::NextChapter),
            if self.last_step() {
                text::practice::NEXT_CHAPTER.as_str()
            } else {
                text::practice::NEXT_STEP.as_str()
            },
            text::practice::THIS_IS_THE_LAST_STEP.as_str(),
        )];
        if self.playable() {
            offers.extend([
                Offer::new(
                    PuzzleCommand::Retry,
                    has(LessonAction::Retry),
                    text::practice::STEP_RESTARTED.as_str(),
                    text::practice::NOTHING_TO_RETRY_YET.as_str(),
                ),
                Offer::new(
                    PuzzleCommand::Hint,
                    has(LessonAction::Hint),
                    text::practice::HINT_SHOWN.as_str(),
                    text::practice::NO_HINT_NOW.as_str(),
                ),
            ]);
        }
        offers.push(Offer::new(
            PuzzleCommand::Back,
            has(LessonAction::Previous),
            text::practice::PREVIOUS_STEP.as_str(),
            text::practice::THIS_IS_THE_FIRST_STEP.as_str(),
        ));
        offers
    }

    /// A spoken move belongs to this step after these moves; another drops a choice waiting.
    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = format!("{}:{}:{}", self.chapter, self.step, self.moves.len());
        let line = san_from(&self.step().fen, &self.moves);
        let (grammar, listening) = (
            offered_grammar(&self.voice_offers()),
            self.voice_listening(),
        );
        self.play
            .voice
            .sync(&context, Some(line), grammar, listening, cx);
    }

    /// `text` said clearly, with voice on: as the recognizer's phrase reaches the lesson.
    #[cfg(any(test, feature = "test-support"))]
    pub fn hear(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.play.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    /// The opponent answers: a scripted or solved reply after a beat, else the engine.
    fn respond(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if status.over
            || status.turn == status.player
            || !self.playable()
            || self.engine.thinking
            || self.reply.is_some()
        {
            return;
        }
        if let Some(reply) = status.reply {
            let at = self.moves.len();
            self.reply = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REPLY).await;
                this.update(cx, |this, cx| {
                    this.reply = None;
                    if this.moves.len() == at {
                        this.play(reply, cx);
                    }
                })
                .ok();
            }));
            return;
        }
        if !status.engine {
            return;
        }
        let (fen, moves) = (self.step().fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            350,
            true,
            |this, reply, cx| this.play(reply, cx),
            cx,
        );
    }

    fn show_hint(&mut self, cx: &mut Context<Self>) {
        if !self.your_turn() || self.engine.thinking {
            return;
        }
        let step = self.step();
        let known = lessons::hint(&step.fen, &step.task, &self.moves).unwrap_or_else(|cause| {
            warn(&cause);
            None
        });
        if let Some(known) = known {
            self.hint = Some(known);
            self.redraw(cx);
            return;
        }
        // A walk the moves left cannot finish has no hint: the engine plays chess, not walks.
        if matches!(step.task, lessons::Task::Visit { .. }) {
            return;
        }
        let (fen, moves) = (step.fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            600,
            false,
            |this, best, cx| {
                if this.your_turn() {
                    this.hint = Some(best);
                    this.redraw(cx);
                }
            },
            cx,
        );
    }

    fn takeback(&mut self, cx: &mut Context<Self>) {
        if self.engine.thinking {
            return;
        }
        self.engine.cancel(cx);
        self.reply = None;
        self.hint = None;
        self.wrong = false;
        let player = self.status().player;
        self.moves = taken_back(&self.moves, |kept| self.status_after(kept).turn == player);
        self.moved(cx);
    }

    /// The last step solved finishes the chapter: saved once as a `lesson` run.
    fn save(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if !status.over || status.success != Some(true) || !self.last_step() {
            return;
        }
        let id = self.chapter().id.clone();
        if self.saved.as_ref() == Some(&id) {
            return;
        }
        self.saved = Some(id.clone());
        let run = run::input(
            RunKind::Lesson,
            id,
            1.,
            [
                ("course", self.course.id.as_str().into()),
                ("steps", self.chapter().steps.len().into()),
            ],
        );
        self.records.save(
            run,
            "lesson",
            |this: &mut Self| &mut this.records,
            |this, saved, cx| match saved {
                Ok(saved) => cx.emit(TrainerEvent::Saved(saved.summary)),
                // Saved again when the chapter is finished again.
                Err(_) => this.saved = None,
            },
            cx,
        );
    }

    fn render_chapters(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let page = cx.entity().downgrade();
        let items = self
            .course
            .chapters
            .iter()
            .map(|chapter| TrainingItem {
                id: chapter.id.clone(),
                title: chapter.title.clone(),
                done: finished(self.records.summary(), &chapter.id),
                aside: None,
            })
            .collect();
        v_flex()
            .gap(space::S)
            .p(space::M)
            .border_1()
            .border_color(palette.border)
            .rounded(radii::BOX)
            .bg(palette.elevated)
            .child(
                h_flex()
                    .gap(space::XS)
                    .min_w_0()
                    .child(
                        Button::new("lesson-back")
                            .ghost()
                            .small()
                            .icon(icon("chevron-left"))
                            .accessibility_label(text::practice::ALL_COURSES)
                            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                    )
                    .child(widgets::heading(self.course.title.clone(), palette).truncate()),
            )
            .child(run::training_list(
                vec![(None, items)],
                &self.chapter().id,
                move |id, _, cx| {
                    page.update(cx, |page, cx| {
                        if let Some(index) = page
                            .course
                            .chapters
                            .iter()
                            .position(|chapter| chapter.id == id)
                        {
                            page.open_step(0, index, cx);
                        }
                    })
                    .ok();
                },
                palette,
            ))
    }

    /// How the step stands: done, the engine missing, your turn, or the other side's.
    fn lesson_banner(&self, status: &Status) -> widgets::StatusBanner {
        let over = status.over;
        let success = status.success == Some(true);
        let thinking = self.engine.thinking;
        let your_turn = self.your_turn();
        let missing = self.engine.ready == Some(false);
        let side = if self.player() == Color::White {
            text::SIDE_WHITE
        } else {
            text::SIDE_BLACK
        };
        let other = if side == text::SIDE_WHITE {
            text::SIDE_BLACK
        } else {
            text::SIDE_WHITE
        };
        let step = self.step();
        let mut busy = false;
        let (tone, glyph, title, detail) = if over {
            (
                if success { Tone::Win } else { Tone::Loss },
                if success {
                    icon("trophy")
                } else {
                    icon("flag")
                },
                outcome(status),
                None,
            )
        } else if status.engine && missing {
            engine_missing(text::practice::TO_PLAY_THIS_OUT.as_str())
        } else if your_turn {
            (
                if self.wrong { Tone::Alert } else { Tone::Plain },
                if self.wrong {
                    icon("x")
                } else {
                    icon("mouse-pointer-click")
                },
                if self.wrong && matches!(step.task, lessons::Task::Visit { .. }) {
                    text::practice::THAT_MOVE_GIVES_CHECK_TRY_ANOTHER.to_string()
                } else if self.wrong {
                    text::practice::NOT_THE_MOVE_TRY_AGAIN.to_string()
                } else {
                    text::practice::YOUR_TURN.to_string()
                },
                Some(goal(&step.task, side.as_str())),
            )
        } else {
            busy = thinking;
            (
                Tone::Plain,
                icon("mouse-pointer-click"),
                if thinking {
                    text::practice::STOCKFISH_IS_THINKING.to_string()
                } else {
                    text::practice::to_move(other)
                },
                None,
            )
        };
        widgets::StatusBanner::new(tone, glyph, title.into())
            .busy(busy)
            .announce()
            .when_some(detail.map(SharedString::from), |banner, value| {
                banner.detail(value)
            })
            .when(status.engine && missing && !status.over, |banner| {
                banner.extra(kchess_ui_nav::engine_setup::actions("engine-setup", None))
            })
    }

    /// Hint, Take back, Flip board and Retry while the step plays, then Previous and Next.
    fn render_lesson_actions(&self, status: &Status, cx: &Context<Self>) -> Div {
        let over = status.over;
        let success = status.success == Some(true);
        let thinking = self.engine.thinking;
        let your_turn = self.your_turn();
        let playable = self.playable();
        let step = self.step();
        let chapters = self.course.chapters.len();
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(playable, |actions| {
                actions
                    .child(
                        hint_button("lesson-hint", your_turn && !thinking)
                            .on_click(cx.listener(|this, _, _, cx| this.show_hint(cx))),
                    )
                    .when(matches!(step.task, lessons::Task::Play { .. }), |actions| {
                        actions.child(
                            takeback_button("lesson-takeback", !self.moves.is_empty() && !thinking)
                                .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
                        )
                    })
                    .child(
                        flip_button("lesson-flip", cx)
                            .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
                    )
                    .child(
                        Button::new("lesson-retry")
                            .when(over && !success, |button| button.primary())
                            .when(!(over && !success), |button| button.outline())
                            .icon(icon("rotate-cw"))
                            .label(text::TRY_AGAIN)
                            .disabled(self.moves.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_step(this.step, this.chapter, cx)
                            })),
                    )
            })
            .when(self.step > 0, |actions| {
                actions.child(
                    Button::new("lesson-previous")
                        .outline()
                        .icon(icon("chevron-left"))
                        .accessibility_label(text::practice::PREVIOUS_STEP)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_step(this.step - 1, this.chapter, cx)
                        })),
                )
            })
            .when(
                !self.last_step() || self.chapter + 1 < chapters,
                |actions| {
                    actions.child(
                        widgets::trailing_icon(
                            Button::new("lesson-next")
                                .when(over && success, |button| button.primary())
                                .when(!(over && success), |button| button.outline()),
                            if self.last_step() {
                                text::practice::NEXT_CHAPTER
                            } else {
                                text::practice::NEXT
                            },
                            "chevron-right",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                    )
                },
            )
    }

    fn render_panel(
        &self,
        height: Length,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let status = self.status();
        let playable = self.playable();
        let step = self.step();
        let banner = playable.then(|| self.lesson_banner(&status));
        let actions = self.render_lesson_actions(&status, cx);
        widgets::side_panel(palette)
            .h(height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .id("lesson-panel")
            .test_support()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap(space::S)
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(widgets::heading(self.chapter().title.clone(), palette))
                            .when(self.chapter().steps.len() > 1, |title| {
                                title.child(widgets::hint(
                                    format!("{} / {}", self.step + 1, self.chapter().steps.len()),
                                    palette,
                                ))
                            }),
                    )
                    .child(widgets::view_toggles(cx)),
            )
            .child(
                v_flex()
                    .gap(space::S)
                    .text_size(font::LARGE)
                    .line_height(relative(1.5))
                    .children(
                        step.text
                            .split("\n\n")
                            .map(|paragraph| div().child(paragraph.trim().to_string())),
                    ),
            )
            .children(banner)
            .children(engine_error(&self.engine, palette))
            .child(actions)
            .when(!self.moves.is_empty(), |panel| {
                panel.child(widgets::hint(
                    san_from(&step.fen, &self.moves).join(" "),
                    palette,
                ))
            })
            .into_any_element()
    }
}

impl Render for Lesson {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let narrow = !kchess_ui_nav::size_class::SizeClass::of(self.play.layout.width(window))
            .is_expanded_or_larger();
        // The board's column: the board and the move box's row, the chapters beside it when wide.
        let beside = if narrow {
            px(0.)
        } else {
            CHAPTERS_WIDTH + LAYOUT_GAP
        };
        let (board_size, panel_height) =
            self.play
                .layout
                .board_and_panel_beside(beside, widgets::MOVE_BOX_ROW, window);
        let voice = voice_bar(
            &self.play.voice,
            (
                "lesson-voice",
                text::practice::SAY_E_FOUR_HINT_OR_NEXT.as_str(),
            ),
            self.voice_listening(),
            offered_grammar(&self.voice_offers()),
            cx,
        );
        let board = board_column(
            "lesson-column",
            board_size,
            &self.play,
            self.your_turn(),
            voice,
            &palette,
        );
        let chapters = self.render_chapters(cx, &palette);
        let board_column = if narrow {
            v_flex()
                .flex_none()
                .gap(LAYOUT_GAP)
                .child(board)
                .child(chapters.w(board_size))
                .into_any_element()
        } else {
            h_flex()
                .items_start()
                .flex_none()
                .gap(LAYOUT_GAP)
                .child(widgets::nested_scroll(
                    chapters
                        .w(CHAPTERS_WIDTH)
                        .max_h(board_size)
                        .id("lesson-chapters"),
                    &self.list_scroll,
                ))
                .child(board)
                .into_any_element()
        };
        let panel = self.render_panel(panel_height, cx, &palette);
        div().size_full().child(
            self.play
                .layout
                .render("lesson", board_column, panel, window, cx),
        )
    }
}
