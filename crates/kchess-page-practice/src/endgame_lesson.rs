//! One endgame course: its chapters, each a few steps to read, follow or
//! solve, against scripted replies or Stockfish. A finished chapter is saved as a `lesson` run.

use kchess_contracts::calls;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{RunKind, RunSummary};
use kchess_domain::training::lessons::{self, Goal, Reason, Status};
use shakmaty::Color;

use super::endgame_board::{Shown, taken_back};
use super::endgames::{Chapter, Course, Step, TrainerEvent, finished};
use super::engine_move::{EngineMove, HasEngine};
use super::run::{self, TrainingItem};
use crate::board::{Arrow, BoardEvent, BoardState, ChessBoard, Circle};
use crate::core::AppCore;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::{Palette, radii};
use crate::voice::moves::{
    Access, BoardBar, Offer, Said, Turn, VoiceMoves, board_bar, offered_grammar,
};
use crate::widgets::{self, Tone};
use kchess_domain::training::endgames::san_from;
use kchess_domain::voice::PuzzleCommand;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{LAYOUT_GAP, PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

/// The chapters' column beside the board, and the page width below which it goes under it.
const CHAPTERS_WIDTH: Pixels = px(250.);
const NARROW: Pixels = px(860.);
/// A scripted reply comes after a beat.
const REPLY: Duration = Duration::from_millis(450);

/// What a finished step's reason reads as.
fn reason_title(reason: Reason) -> &'static str {
    match reason {
        Reason::Read => "",
        Reason::LineDone => "Well done",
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
    let moves = |within: u32| format!("{within} {}", if within == 1 { "move" } else { "moves" });
    match task {
        lessons::Task::Read => String::new(),
        lessons::Task::Line { .. } => format!("Find the best move for {side}"),
        lessons::Task::Mate { within: 1 } => "Checkmate in one move".into(),
        lessons::Task::Mate { within } => format!("Checkmate in {within} moves"),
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
    }
}

/// A logged lesson rule that failed.
fn warn(cause: &str) {
    crate::log::write(Level::Warn, "endgame-lesson", cause);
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

pub struct EndgameLesson {
    /// The scroll of the list inside it, kept to the list (`widgets::nested_scroll`).
    list_scroll: widgets::NestedScroll,
    course: Course,
    summary: Option<RunSummary>,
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
    board: Entity<ChessBoard>,
    move_box: crate::game::surface::MoveBox,
    /// Spoken moves, and the lesson's buttons said aloud.
    voice: VoiceMoves,
    layout: PlayLayout,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TrainerEvent> for EndgameLesson {}

impl HasEngine for EndgameLesson {
    fn engine(&mut self) -> &mut EngineMove {
        &mut self.engine
    }
}

impl EndgameLesson {
    pub(crate) fn new(
        course: Course,
        summary: Option<RunSummary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> EndgameLesson {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let settings = cx.global::<SettingsHandle>().0.clone();
        let voice = crate::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.on_move(uci, cx);
                }
            }),
            typed,
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
            cx.subscribe(&voice, |this, _, event: &crate::voice::VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
        ];
        // The first chapter not yet finished.
        let chapter = course
            .chapters
            .iter()
            .position(|chapter| !finished(summary.as_ref(), &chapter.id))
            .unwrap_or(0);
        let mut lesson = EndgameLesson {
            list_scroll: widgets::NestedScroll::new(),
            course,
            summary,
            chapter,
            step: 0,
            moves: Vec::new(),
            hint: None,
            wrong: false,
            flipped: false,
            saved: None,
            reply: None,
            engine: EngineMove::default(),
            board,
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Endgames, cx),
            layout: PlayLayout::under(tab_bar_height::<crate::Tab>),
            _subscriptions: subscriptions,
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

    fn your_turn(&self) -> bool {
        let status = self.status();
        self.playable() && !status.over && status.turn == status.player
    }

    fn player(&self) -> Color {
        kchess_domain::color::from_name(self.status().player).unwrap_or(Color::White)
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
                self.board.update(cx, |board, cx| board.undo_move(cx));
            }
        }
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let variant = kchess_domain::variant::Variant::Standard;
        let position = kchess_domain::rules::setup_start(variant, &self.status().fen);
        if let Some(uci) = self.move_box.take(position.as_ref(), window, cx) {
            self.on_move(&uci, cx);
        }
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
        self.voice
            .sync(&context, Some(line), grammar, listening, cx);
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = kchess_domain::variant::Setup::standard_at(&self.status().fen);
        let Some(heard) = self.voice.heard(event, &setup.fen, self.your_turn(), cx) else {
            return;
        };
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
        match self.voice.hear_offered(&heard, &setup, turn, &offers, cx) {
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

    /// `text` said clearly, with voice on: as the recognizer's phrase reaches the lesson.
    #[cfg(any(test, feature = "test-support"))]
    pub fn hear(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.control.hear_clearly(text);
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
        let saved = cx.global::<AppCore>().request(calls::SaveRun {
            run: run::input(
                RunKind::Lesson,
                id,
                1.,
                [
                    ("course", self.course.id.as_str().into()),
                    ("steps", self.chapter().steps.len().into()),
                ],
            ),
        });
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            this.update(cx, |this, cx| match saved {
                Ok(saved) => {
                    cx.emit(TrainerEvent::Saved(saved.summary.clone()));
                    this.summary = Some(saved.summary);
                    cx.notify();
                }
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "endgame-lesson",
                        &format!("Could not save progress: {}", cause.message),
                    );
                    this.saved = None;
                }
            })
            .ok();
        })
        .detach();
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let status = self.status();
        let before = self
            .moves
            .split_last()
            .map(|(last, earlier)| (self.status_after(earlier).fen, last));
        let shown = Shown {
            fen: &status.fen,
            last: before
                .as_ref()
                .map(|(fen, last)| (fen.as_str(), last.as_str())),
            player: self.player(),
            flipped: self.flipped,
            your_turn: self.your_turn(),
            hint: self.hint.as_deref(),
            // The pieces show while there is nothing to play, and once the step is over.
            reveal: status.over || !self.playable(),
        };
        let marks = |state: &mut BoardState| {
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
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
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
                done: finished(self.summary.as_ref(), &chapter.id),
                aside: None,
            })
            .collect();
        v_flex()
            .gap(px(8.))
            .p(px(12.))
            .border_1()
            .border_color(palette.border)
            .rounded(radii::BOX)
            .bg(palette.elevated)
            .child(
                h_flex()
                    .gap(px(4.))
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
            (
                Tone::Alert,
                icon("triangle-alert"),
                "Stockfish not found".to_string(),
                Some("Install or choose an engine in Settings to play this out".to_string()),
            )
        } else if your_turn {
            (
                if self.wrong { Tone::Alert } else { Tone::Plain },
                if self.wrong {
                    icon("x")
                } else {
                    icon("mouse-pointer-click")
                },
                if self.wrong {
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
            .gap(px(8.))
            .when(playable, |actions| {
                actions
                    .child(
                        Button::new("lesson-hint")
                            .outline()
                            .icon(icon("lightbulb"))
                            .label("Hint")
                            .disabled(!your_turn || thinking)
                            .on_click(cx.listener(|this, _, _, cx| this.show_hint(cx))),
                    )
                    .when(matches!(step.task, lessons::Task::Play { .. }), |actions| {
                        actions.child(
                            Button::new("lesson-takeback")
                                .outline()
                                .icon(icon("undo-2"))
                                .label("Take back")
                                .disabled(self.moves.is_empty() || thinking)
                                .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
                        )
                    })
                    .child(
                        Button::new("lesson-flip")
                            .outline()
                            .icon(icon("arrow-up-down"))
                            .tooltip(kchess_ui_board::flip_label(cx))
                            .accessibility_label("Flip board")
                            .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
                    )
                    .child(
                        Button::new("lesson-retry")
                            .when(over && !success, |button| button.primary())
                            .when(!(over && !success), |button| button.outline())
                            .icon(icon("rotate-ccw"))
                            .label("Retry")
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
                    .gap(px(8.))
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
                    .gap(px(8.))
                    .text_size(px(14.))
                    .line_height(relative(1.5))
                    .children(
                        step.text
                            .split("\n\n")
                            .map(|paragraph| div().child(paragraph.trim().to_string())),
                    ),
            )
            .children(banner)
            .children(self.engine.error.clone().map(|error| {
                div()
                    .text_size(px(12.))
                    .text_color(palette.error)
                    .child(error)
            }))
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

impl Render for EndgameLesson {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let narrow = self.layout.width(window) <= NARROW;
        // The board's column: the board and the move box's row, the chapters beside it when wide.
        let beside = if narrow {
            px(0.)
        } else {
            CHAPTERS_WIDTH + LAYOUT_GAP
        };
        let (board_size, panel_height) =
            self.layout
                .board_and_panel_beside(beside, widgets::MOVE_BOX_ROW, window);
        let your_turn = self.your_turn();
        let entry = widgets::move_entry(&self.move_box.input, your_turn, &palette);
        let listening = self.voice_listening();
        let (voice, voice_line) = board_bar(
            &self.voice,
            cx.entity().downgrade(),
            Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| this.on_move(uci, cx),
            },
            BoardBar {
                id: "lesson-voice",
                hint: "Say “E four”, “hint” or “next”",
                active: listening,
                listening,
                grammar: offered_grammar(&self.voice_offers()),
            },
            cx,
        );
        let board = v_flex()
            .id("lesson-column")
            .test_support()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(crate::board::resizable(&self.board))
            .child(widgets::input_row(entry, voice))
            .children(voice_line)
            .children(self.move_box.message(&palette));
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
        div().size_full().child(self.layout.render(
            "endgame-lesson",
            board_column,
            panel,
            window,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{EndgameLesson, LessonAction, goal, outcome, unreadable};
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
        let course = crate::endgames::courses()[0].clone();
        let steps = course.chapters[0].steps.len();
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| EndgameLesson::new(course, None, window, cx)));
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
