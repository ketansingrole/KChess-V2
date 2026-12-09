//! One course of Practice → Lessons or Endgames: its chapters, each a few steps to read, follow,
//! walk or solve, against scripted replies or Stockfish. A finished chapter is saved as a
//! `lesson` run.

use kchess_ui::space;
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
fn reason_title(reason: Reason) -> &'static str {
    match reason {
        Reason::Read => "",
        Reason::LineDone => "Well done",
        Reason::Visited => "Every square reached",
        Reason::Checkmate => "Checkmate",
        Reason::Mated => "You were checkmated",
        Reason::Stalemate => "Stalemate",
        Reason::Insufficient => "Insufficient material",
        Reason::Repetition => "Threefold repetition",
        Reason::FiftyMoves => "Fifty-move rule",
        Reason::Promoted => "Promoted — the rest is technique",
        Reason::BareKing => "Only a bare king is left",
        Reason::Reached => "Key square reached",
        Reason::Confined => "The king is boxed in",
        Reason::Held => "Draw held",
        Reason::OutOfMoves => "Out of moves",
        Reason::MaterialLost => "Material lost",
        Reason::Lost => "The position slipped away",
    }
}

/// How a finished step ended; a draw held by a drawing rule says so.
fn outcome(status: &Status) -> String {
    let Some(reason) = status.reason.filter(|_| status.over) else {
        return String::new();
    };
    let title = reason_title(reason);
    if status.success == Some(true)
        && matches!(
            reason,
            Reason::Stalemate | Reason::Insufficient | Reason::Repetition | Reason::FiftyMoves
        )
    {
        format!("Draw held — {}", title.to_lowercase())
    } else {
        title.to_string()
    }
}

/// What the step asks, while it is yours to play.
fn goal(task: &lessons::Task, side: &str) -> String {
    let moves = |within: u32| widgets::format_counted(f64::from(within), "move", "moves");
    match task {
        lessons::Task::Read => String::new(),
        lessons::Task::Line { .. } => format!("Find the best move for {side}"),
        lessons::Task::Mate { within: 1 } => "Checkmate in one move".into(),
        lessons::Task::Mate { within } => format!("Checkmate in {within} moves"),
        lessons::Task::Visit { within, .. } => {
            format!("Land on every marked square within {}", moves(*within))
        }
        lessons::Task::Play { goal, within, .. } => {
            let moves = moves(*within);
            match goal {
                Goal::Mate => format!("Checkmate the engine within {moves}"),
                Goal::Win => format!("Win against the engine within {moves}"),
                Goal::Draw => format!("Hold the draw for {moves}"),
                Goal::Reach => format!("Bring your king to a marked square within {moves}"),
                Goal::Confine => format!("Box the king into the marked area within {moves}"),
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
            Some("Say “next” for the next step")
        } else if self.status().over {
            Some("Say “next” or “retry”")
        } else {
            None
        };
        let turn = Turn {
            taking: self.your_turn(),
            idle,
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
                "Next chapter"
            } else {
                "Next step"
            },
            "This is the last step",
        )];
        if self.playable() {
            offers.extend([
                Offer::new(
                    PuzzleCommand::Retry,
                    has(LessonAction::Retry),
                    "Step restarted",
                    "Nothing to retry yet",
                ),
                Offer::new(
                    PuzzleCommand::Hint,
                    has(LessonAction::Hint),
                    "Hint shown",
                    "No hint now",
                ),
            ]);
        }
        offers.push(Offer::new(
            PuzzleCommand::Back,
            has(LessonAction::Previous),
            "Previous step",
            "This is the first step",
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
                            .accessibility_label("All courses")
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
            "White"
        } else {
            "Black"
        };
        let other = if side == "White" { "Black" } else { "White" };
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
            engine_missing("to play this out")
        } else if your_turn {
            (
                if self.wrong { Tone::Alert } else { Tone::Plain },
                if self.wrong {
                    icon("x")
                } else {
                    icon("mouse-pointer-click")
                },
                if self.wrong && matches!(step.task, lessons::Task::Visit { .. }) {
                    "That move gives check — try another".to_string()
                } else if self.wrong {
                    "Not the move — try again".to_string()
                } else {
                    "Your turn".to_string()
                },
                Some(goal(&step.task, side)),
            )
        } else {
            busy = thinking;
            (
                Tone::Plain,
                icon("mouse-pointer-click"),
                if thinking {
                    "Stockfish is thinking…".to_string()
                } else {
                    format!("{other} to move")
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
                            .label("Try again")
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
                        .accessibility_label("Previous step")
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
                                "Next chapter"
                            } else {
                                "Next"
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
            ("lesson-voice", "Say “E four”, “hint” or “next”"),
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

#[cfg(test)]
mod tests {
    use super::{Lesson, LessonAction, PlaysOut as _, goal, outcome, unreadable};
    use kchess_contracts::calls;
    use kchess_contracts::types::{RunKind, RunSaved, RunSummary};
    use kchess_domain::training::lessons::{self, Goal, Reason, Status, Task};
    use serde_json::json;

    /// A move that mates at once from `fen`, if there is one.
    fn mate_in_one(fen: &str) -> Option<String> {
        use shakmaty::fen::Fen;
        use shakmaty::uci::UciMove;
        use shakmaty::{CastlingMode, Chess, Position as _};
        let position: Chess = fen
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?;
        position.legal_moves().into_iter().find_map(|m| {
            let mut after = position.clone();
            after.play_unchecked(m);
            after
                .is_checkmate()
                .then(|| UciMove::from_move(m, CastlingMode::Standard).to_string())
        })
    }

    fn summary() -> RunSummary {
        serde_json::from_value(json!({
            "kind": RunKind::Lesson, "best": {}, "recent": [], "total": 0,
        }))
        .expect("a summary")
    }

    /// The first course's first chapter, played as its hints say: each step read or solved
    /// opens the next, a wrong move is refused, and the chapter finished is saved once.
    #[gpui_kit::test]
    fn a_chapter_is_read_and_solved_to_its_end(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        crate::engine_move::testing::script_first_legal_moves(&script);
        let course =
            crate::courses::in_groups(&kchess_domain::training::lessons::ENDGAME_GROUPS)[0].clone();
        let steps = course.chapters[0].steps.len();
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| Lesson::new(course, None, window, cx)));
        app.cx().run_until_parked();
        let mut wrong_tried = false;
        // Whether the last step was played out rather than solved.
        let mut skipped = false;
        for _ in 0..4 * steps {
            let at = app.with_window(|_, cx| {
                lesson.update(cx, |lesson, cx| {
                    let at = (lesson.chapter, lesson.step);
                    if lesson.chapter > 0 {
                        return at;
                    }
                    if let Some(next) = lesson.next_on_return() {
                        lesson.act(next, cx);
                    } else if lesson.your_turn() {
                        let step = lesson.step();
                        let known = lessons::hint(&step.fen, &step.task, &lesson.moves)
                            .expect("the step reads");
                        let shown = known.is_some();
                        let Some(hint) = known.or_else(|| mate_in_one(&lesson.status().fen)) else {
                            // A step played out against the engine: on to the next.
                            let skip = [LessonAction::Next, LessonAction::NextChapter];
                            let next = skip
                                .into_iter()
                                .find(|next| lesson.actions().contains(next));
                            lesson.act(next.expect("a step after it"), cx);
                            skipped = true;
                            return at;
                        };
                        skipped = false;
                        if !wrong_tried && hint != "a1a2" {
                            wrong_tried = true;
                            lesson.on_move("a1a2", cx);
                            assert!(lesson.wrong, "refused");
                            assert!(lesson.moves.is_empty() || lesson.your_turn());
                        }
                        if shown {
                            lesson.act(LessonAction::Hint, cx);
                            assert_eq!(lesson.hint.as_deref(), Some(hint.as_str()));
                        }
                        lesson.on_move(&hint, cx);
                        assert!(!lesson.wrong);
                        assert_eq!(lesson.hint, None);
                    }
                    at
                })
            });
            if at.0 > 0 {
                break;
            }
            app.cx()
                .executor()
                .advance_clock(std::time::Duration::from_secs(1));
            app.cx().run_until_parked();
        }
        app.with_window(|_, cx| {
            let lesson = lesson.read(cx);
            assert_eq!((lesson.chapter, lesson.step), (1, 0), "the next chapter");
            assert!(lesson.actions().contains(&LessonAction::Back));
        });
        let saved = script.calls::<calls::SaveRun>();
        if skipped {
            assert!(saved.is_empty(), "{saved:?}");
        } else {
            assert_eq!(saved.len(), 1, "{saved:?}");
            assert_eq!(saved[0][0]["kind"], json!(RunKind::Lesson));
        }
        app.with_window(|_, cx| {
            lesson.update(cx, |lesson, cx| {
                lesson.act(LessonAction::Flip, cx);
                assert!(lesson.flipped);
                lesson.act(LessonAction::Next, cx);
                if lesson.step > 0 {
                    lesson.act(LessonAction::Previous, cx);
                }
                assert_eq!(lesson.step, 0);
                assert!(!lesson.actions().contains(&LessonAction::Previous));
            })
        });
    }

    /// The fork is explained with Black in check, so Black is to move, yet the chapter is played
    /// as White: the reading is shown from White's side, as its exercises are.
    #[gpui_kit::test]
    fn a_reading_faces_the_side_that_plays_its_chapter(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let course = crate::courses::courses()
            .iter()
            .find(|course| course.id == "tactics-1")
            .expect("Tactics I")
            .clone();
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| Lesson::new(course, None, window, cx)));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            let lesson = lesson.read(cx);
            assert!(matches!(lesson.step().task, lessons::Task::Read));
            assert_eq!(lesson.status().turn, "black");
            assert_eq!(lesson.player(), shakmaty::Color::White);
        });
    }

    /// The Pieces' first chapter, walked as its hints say: the marked squares go as they are
    /// landed on, a move that would check the king is refused, and the chapter is saved once.
    #[gpui_kit::test]
    fn a_walk_marks_the_squares_left_and_refuses_a_check(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_domain::training::lessons::LESSON_GROUPS;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        let course = crate::courses::in_groups(&LESSON_GROUPS)[0].clone();
        assert_eq!(course.id, "the-pieces");
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| Lesson::new(course, None, window, cx)));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            lesson.update(cx, |lesson, cx| {
                // The rook's chapter opens on a step to read.
                assert_eq!(lesson.next_on_return(), Some(LessonAction::Next));
                lesson.act(LessonAction::Next, cx);
                assert!(matches!(lesson.step().task, Task::Visit { .. }));
                assert_eq!(lesson.status().targets, ["a7", "e7", "e3"]);
                // a8 would check the king on h8: refused, and the rook stays.
                lesson.on_move("a1a8", cx);
                assert!(lesson.wrong && lesson.moves.is_empty());
                lesson.on_move("a1a7", cx);
                assert!(!lesson.wrong);
                assert_eq!(lesson.status().targets, ["e7", "e3"]);
                assert!(lesson.your_turn(), "the other side never moves");
            })
        });
        for _ in 0..12 {
            let done = app.with_window(|_, cx| {
                lesson.update(cx, |lesson, cx| {
                    if let Some(next) = lesson.next_on_return() {
                        if lesson.last_step() {
                            return true;
                        }
                        lesson.act(next, cx);
                    } else {
                        let step = lesson.step();
                        let hint = lessons::hint(&step.fen, &step.task, &lesson.moves)
                            .expect("the step reads")
                            .expect("a walk has a hint");
                        lesson.on_move(&hint, cx);
                        assert!(!lesson.wrong, "{hint}");
                    }
                    false
                })
            });
            app.cx().run_until_parked();
            if done {
                break;
            }
        }
        app.with_window(|_, cx| {
            let lesson = lesson.read(cx);
            let status = lesson.status();
            assert!(lesson.last_step());
            assert_eq!(status.reason, Some(Reason::Visited));
            assert!(status.targets.is_empty());
        });
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["variant"], json!("bp-rook"));
    }

    #[test]
    fn steps_say_what_they_ask() {
        assert_eq!(
            goal(&Task::Mate { within: 1 }, "White"),
            "Checkmate in one move"
        );
        let hold = Task::Play {
            goal: Goal::Draw,
            within: 1,
            squares: Vec::new(),
        };
        assert_eq!(goal(&hold, "Black"), "Hold the draw for 1 move");
        assert_eq!(
            goal(&Task::Line { moves: Vec::new() }, "Black"),
            "Find the best move for Black"
        );
        let walk = Task::Visit {
            squares: vec!["a5".into()],
            within: 3,
        };
        assert_eq!(
            goal(&walk, "White"),
            "Land on every marked square within 3 moves"
        );
    }

    #[test]
    fn a_drawing_rule_reads_as_a_held_draw() {
        let ended = |success| Status {
            over: true,
            success: Some(success),
            reason: Some(Reason::Stalemate),
            ..unreadable()
        };
        assert_eq!(outcome(&ended(true)), "Draw held — stalemate");
        assert_eq!(outcome(&ended(false)), "Stalemate");
        assert_eq!(outcome(&unreadable()), "");
    }
}
