//! The analysis board: a move tree explored on the
//! board, Stockfish's lines and arrows for the position shown, Lichess's cloud evaluation, and the
//! session the profile keeps (`sessions.analysis`), so it opens as it was left.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_contracts::types::AnalysisTool as Tool;
use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_contracts::said::Said;
use kchess_ui::text;
use kchess_ui::theme::font;

// The app's services, the design system, the board and the shell, under the names this page's
// modules use.
use kchess_ui::{name_dialog, theme};
use kchess_ui_app::{
    accounts, core, lichess_engines, loading, log, prefs, quit, reviews, setting_notice, settings,
    studies, timer,
};
use kchess_ui_board::{
    ai, board, engine_view, export, game, notation, position_engine, sound, voice, widgets,
};
use kchess_ui_data::game_db;
use kchess_ui_nav::{part, play_layout};

mod computer_practice;
mod document;
mod edits;
mod engine;
mod evaluations;
mod follow;
mod import;
mod input;
mod load;
mod moves;
mod notes;
mod novelty;
mod opening_report;
mod page;
mod position;
mod practice;
mod review;
mod session;
mod study;
mod study_bar;
mod tree_view;
mod view;

// What the app's end-to-end tests name.
#[cfg(feature = "test-support")]
pub use study_bar::save_game;

use crate::game::surface::TakesKeys as _;
use crate::game::tree::TreePgn as _;
use engine::prefs_lines;
use kchess_contracts::calls;
use kchess_contracts::types::AnalysisUpdate;
use kchess_ui_nav::page::PageKey;
use tree_view::TreeView;

/// What the analysis board's own keys do.
#[derive(Clone, Copy)]
pub enum AnalysisKey {
    Engine,
    Threat,
    Best,
    Comment,
    Explorer,
    Delete,
    NextError,
    Glyph,
}

/// The analysis board's own keys, which the shortcuts list shows.
pub const KEYS: &[PageKey<AnalysisKey>] = &[
    PageKey {
        action: AnalysisKey::Engine,
        keys: &["l"],
        shown: text::Message::verbatim("L"),
        does: text::analysis::ENGINE_ON_OR_OFF,
    },
    PageKey {
        action: AnalysisKey::Threat,
        keys: &["x"],
        shown: text::Message::verbatim("X"),
        does: text::analysis::SHOW_THREAT,
    },
    PageKey {
        action: AnalysisKey::Best,
        keys: &["space"],
        shown: text::analysis::SPACE,
        does: text::analysis::PLAY_THE_BEST_MOVE,
    },
    PageKey {
        action: AnalysisKey::Comment,
        keys: &["c"],
        shown: text::Message::verbatim("C"),
        does: text::analysis::COMMENT,
    },
    PageKey {
        action: AnalysisKey::Explorer,
        keys: &["e"],
        shown: text::Message::verbatim("E"),
        does: text::analysis::EXPLORER,
    },
    PageKey {
        action: AnalysisKey::Delete,
        keys: &["delete", "backspace"],
        shown: text::analysis::DELETE,
        does: text::analysis::DELETE_FROM_THE_MOVE_SHOWN,
    },
    PageKey {
        action: AnalysisKey::NextError,
        keys: &["n"],
        shown: text::Message::verbatim("N"),
        does: text::analysis::NEXT_INACCURACY_MISTAKE_OR_BLUNDER_IN,
    },
    PageKey {
        action: AnalysisKey::Glyph,
        keys: &["1", "2", "3", "4", "5", "6"],
        shown: text::Message::verbatim("1 … 6"),
        does: text::analysis::MARK_THE_MOVE_SHOWN_AGAIN_UNMARK,
    },
];

pub use load::{init, new_board, open_linked, open_study, open_synced, replace};
pub use review::Opening;

use crate::voice::moves::{Access, BoardBar, VoiceMoves, board_bar};
use std::future::Future;
use std::time::Duration;

use futures::FutureExt as _;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Redo, Textarea, TextareaState, Undo};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::{CoreError, Level};
use kchess_ui::direction::h_flex;
use shakmaty::{Color, Square};

use crate::board::{Badge, BoardState, ChessBoard};
use crate::core::AppCore;
use crate::engine_view::EVAL_BAR;
use crate::export::Exporter;
use crate::game::STANDARD_FEN;
use crate::game::session::{Resumes, SessionSaver};
use crate::game::surface::Steps;
use crate::game::tree::{
    TreeNode, child_path, comment_text, format_eval, move_glyph, move_number, moves_of, path_of,
    pv_san,
};
use crate::game::view::Way;
use crate::game_db::GameDbHandle;
use crate::part::Part;
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, panel_style};
use crate::settings::SettingsHandle;
use crate::studies::StudyHandle;
use crate::study_bar::{STUDY_BAR, StudyBar};
use crate::theme::{Palette, radii, tint};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_contracts::types::{AnalysisSession, SessionDocument, SessionKind, Sessions};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::icon;
use kchess_ui_board::live_game::{Pause, check_again_button};
use kchess_ui_explorer::PositionExplorer;
use position::{game_over, now_square, position_of};

/// Why the board left its study: another window changed the chapter it was saving to.
const STALE_COPY: kchess_ui::text::Message = text::analysis::THIS_STUDY_WAS_CHANGED_IN_ANOTHER;
const CONFLICT: kchess_ui::text::Message = text::analysis::RECOVERED_SESSION_DIFFERS_FROM_THE_SAVED;

/// A study write's answer, which the quit and the page's own handling both wait on.
type StudySave = futures::future::Shared<
    std::pin::Pin<
        Box<dyn Future<Output = Result<kchess_contracts::types::StudyCommandResult, CoreError>>>,
    >,
>;

/// Evaluations kept per position, so stepping back and forth shows them at once.
const CACHE_SIZE: usize = 600;
/// Stepping quickly through a game should not send every position on the way to Lichess.
const CLOUD_DELAY: Duration = Duration::from_millis(300);
/// The evaluation bar's gap to the board; without the bar the board keeps its place.
const EVAL_GAP: Pixels = px(8.);
/// The row above the board that holds what the far side has won.
const MATERIAL_ROW: Pixels = px(18.);

fn shown_tool(cx: &App) -> Tool {
    crate::prefs::get(cx).analysis_tool.unwrap_or(Tool::Moves)
}

/// The choice of how many engine lines to show.
type LinesChoice = SelectState<Vec<SharedString>>;

/// The choice of how many engine lines to show, one to five.
fn lines_select(lines: usize, window: &mut Window, cx: &mut Context<LinesChoice>) -> LinesChoice {
    kchess_ui::relabel::select(
        |_| {
            (1..=5)
                .map(|count| {
                    SharedString::from(text::lines_count(text::Count::of(f64::from(count))))
                })
                .collect()
        },
        Some(IndexPath::new(lines - 1)),
        window,
        cx,
    )
}

/// Why the review or the explorer is held back, and Check again when a check for a Lichess game
/// failed.
fn paused_note(pause: Pause, palette: &Palette) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .gap(space::XS)
        .px(space::S)
        .py(space::XXL)
        .text_size(font::BODY)
        .text_center()
        .text_color(palette.text_muted)
        .child(pause.text())
        .when(pause == Pause::Unverified, |note| {
            note.child(check_again_button("assistance-check-again"))
        })
        .into_any_element()
}

pub struct AnalysisPage {
    root: TreeNode,
    path: String,
    /// Undo and Redo over the tree's edits.
    edits: edits::Edits,
    /// The move whose comment the last change typed, so a comment's typing is one step.
    typing_comment: Option<String>,
    /// The threat is shown (X): the engine searches the position with the other side to move.
    threat: bool,
    orientation: Color,
    /// The saved study the board is showing, and its chapter; edits are saved back to it.
    study: String,
    chapter: String,
    /// The PGN last written to the open study, so opening one does not count as an edit.
    study_pgn: String,
    /// Why the study could not be saved (or a recovered session that differs from it).
    study_error: Option<Said>,
    study_save: kchess_ui_app::timer::Debounce,
    /// The chapter write not yet answered, and its number: the text counts as saved meanwhile,
    /// so a flush waits for it rather than for nothing.
    study_writing: Option<(u64, StudySave)>,
    study_writes: u64,
    /// Bumped whenever another document takes the board, so a late save-as does not link it.
    navigation: u64,
    study_bar: Entity<StudyBar>,
    /// The main line's game review, and practising its mistakes.
    review: review::ReviewState,
    /// The explanation of the review's move on the board.
    explainer: Entity<crate::ai::Explainer>,
    practice: Option<practice::Practice>,
    /// Practising with the computer from a position on the board.
    computer: Option<computer_practice::ComputerPractice>,
    /// The engine made way for a review of this game.
    paused_for_review: bool,
    /// Engine help was lent when the online state last changed: its review is asked for when
    /// that comes back.
    assisted: bool,
    /// The comment and annotation of the move shown.
    notes: notes::Notes,
    /// The move list's scrolling, brought to the move shown after it changes.
    moves_scroll: ScrollHandle,
    reveal_move: std::rc::Rc<std::cell::Cell<bool>>,
    /// The Explorer tool, and whether it was shown at the last render.
    explorer: Entity<PositionExplorer>,
    explorer_open: bool,
    /// The panel beside the board, drawn as a cached view of its own (`render_panel`).
    panel: Entity<Part<AnalysisPage>>,
    exporter: Entity<Exporter>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    move_box: crate::game::surface::MoveBox,
    lines_choice: Entity<SelectState<Vec<SharedString>>>,
    import: Entity<TextareaState>,
    import_error: Option<SharedString>,
    /// A Lichess game being fetched for the import, by its turn: a later import replaces it.
    importing: Option<u64>,
    import_turn: u64,
    /// Shown while the page is open: the engine follows the board.
    attached: bool,
    /// Whether the engine can analyse: `None` until the core says, so the page neither offers
    /// to set Stockfish up nor makes room for nothing while it asks.
    engine_ready: Option<bool>,
    engine_identity: Option<String>,
    /// The engine registered on Lichess the board analyses with, while it is still registered
    /// and plays this variant; this computer's engine otherwise.
    lichess_engine: Option<kchess_contracts::types::LichessEngineChoice>,
    evaluations: evaluations::Evaluations,
    /// The search of the position shown, as every board searches one: its latest update, error
    /// and whether it runs.
    search: crate::position_engine::PositionEngine,
    cloud: Option<kchess_contracts::types::CloudEval>,
    cloud_busy: bool,
    cloud_error: Option<String>,
    /// The cloud lookup under way: replacing it drops the one before, whose answer never lands.
    cloud_task: Option<Task<()>>,
    /// The main line's novelty in the game databases.
    novelty: novelty::Novelty,
    saver: SessionSaver<AnalysisPage>,
    wheel: crate::game::view::Wheel,
    focus: FocusHandle,
    /// Spoken moves, and “back”, “next”, “best move”, “flip board”.
    voice: VoiceMoves,
    /// Moves tried instead of a studied puzzle's solution, waiting for their reviews to be
    /// labelled.
    tried_labels: Vec<Subscription>,
    /// The tried moves already labelled, by path.
    tried_done: Vec<String>,
    /// Moves played without their sound: all but the last of an engine line played at once.
    quiet_moves: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for AnalysisPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The mouse wheel over the board steps along the line shown, as the arrows do; the moves are a
/// tree, so the page steps by `step_by` alone.
impl Steps for AnalysisPage {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        None
    }

    fn step_to(&mut self, _: usize, _: &mut Window, _: &mut Context<Self>) {}

    fn wheel(&mut self) -> &mut crate::game::view::Wheel {
        &mut self.wheel
    }

    fn step_by(&mut self, way: Way, _: &mut Window, cx: &mut Context<Self>) {
        match way {
            Way::On => self.forward(cx),
            Way::Back => self.back(cx),
        }
    }
}

impl Resumes for AnalysisPage {
    fn saver(&mut self) -> &mut SessionSaver<Self> {
        &mut self.saver
    }

    fn snapshot(&mut self, _: &mut Context<Self>) -> SessionDocument {
        SessionDocument::Analysis(AnalysisSession {
            pgn: self.root.pgn_text(),
            path: self.path.clone(),
            orientation: self.orientation,
            study: self.study.clone(),
            chapter: self.chapter.clone(),
        })
    }

    /// The board opens as it was left, unless another document took it while the session was
    /// read: that one is kept, and saved in its place.
    fn resume(&mut self, saved: Option<Sessions>, _: &mut Window, cx: &mut Context<Self>) {
        let Some(mut saved) = saved else {
            return;
        };
        let session = saved.analysis.take();
        if let Some(session) = session.filter(|_| self.navigation == 0) {
            self.reopen(&session, cx);
            self.follow_game(cx);
        } else if self.navigation > 0 || !self.root.children.is_empty() {
            self.schedule_save(cx);
        }
    }
}

impl AnalysisPage {
    fn observe_prefs(cx: &mut Context<Self>) {
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.analysis_engine,
                prefs.analysis_lines,
                prefs.analysis_infinite,
                prefs.analysis_arrows,
                prefs.analysis_tool,
                prefs.analysis_lichess_engine.clone(),
            )
        });
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> AnalysisPage {
        let (root, path, orientation) = (TreeNode::new(None), String::new(), Color::White);
        let page = cx.weak_entity();
        let study_bar = cx.new(|cx| StudyBar::new(page, window, cx));
        let board = cx.new(|_| {
            ChessBoard::new(BoardState::of(
                &position_of(Variant::Standard, STANDARD_FEN).unwrap_or_default(),
                orientation,
                None,
                None,
            ))
        });
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let lines = prefs_lines(cx);
        let lines_choice = cx.new(|cx| lines_select(lines, window, cx));
        let import = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(8)
                .placeholder("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
        });
        let notes_field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(2)
                .placeholder_in_language(text::analysis::WHATS_THE_IDEA_HERE, window, cx)
        });
        let explorer =
            cx.new(|cx| PositionExplorer::new(kchess_ui_explorer::Layout::List, window, cx));
        let subscriptions = Self::subscribe(
            (&explorer, &notes_field, &board, &lines_choice),
            typed,
            window,
            cx,
        );
        Self::observe_prefs(cx);
        let edits = edits::Edits::new(&root, &path);
        let mut page = AnalysisPage {
            root,
            path,
            edits,
            typing_comment: None,
            threat: false,
            orientation,
            study: String::new(),
            chapter: String::new(),
            study_pgn: String::new(),
            study_error: None,
            study_save: Default::default(),
            study_writing: None,
            study_writes: 0,
            navigation: 0,
            study_bar,
            review: review::ReviewState::new(Vec::new()),
            explainer: cx.new(|_| crate::ai::Explainer::default()),
            practice: None,
            computer: None,
            paused_for_review: false,
            assisted: Self::assistance_allowed(cx),
            notes: notes::Notes {
                field: notes_field,
                editing: false,
                filled_for: None,
            },
            moves_scroll: ScrollHandle::new(),
            reveal_move: std::rc::Rc::new(std::cell::Cell::new(true)),
            explorer,
            explorer_open: false,
            panel: Part::panel(|this, window, cx| this.render_panel(window, cx), cx),
            exporter: cx.new(|_| Exporter::default()),
            board,
            layout: PlayLayout::new(cx),
            move_box,
            lines_choice,
            import,
            import_error: None,
            importing: None,
            import_turn: 0,
            attached: false,
            engine_ready: None,
            engine_identity: None,
            lichess_engine: None,
            evaluations: evaluations::Evaluations::new(CACHE_SIZE),
            search: Default::default(),
            cloud: None,
            cloud_busy: false,
            cloud_error: None,
            cloud_task: None,
            novelty: Default::default(),
            saver: SessionSaver::start(SessionKind::Analysis, &[], window, cx),
            wheel: Default::default(),
            focus: cx.focus_handle(),
            voice: VoiceMoves::new(crate::voice::VoiceSource::Analysis, cx),
            tried_labels: Vec::new(),
            tried_done: Vec::new(),
            quiet_moves: false,
            _subscriptions: subscriptions,
        };
        page.redraw(cx);
        page.read_mistakes(cx);
        Self::persist_on_quit(cx);
        page
    }

    /* ── The tree ─────────────────────────────────────────────────────── */

    fn node(&self) -> &TreeNode {
        self.root.node_at(&self.path)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn board_badge(&self, cx: &App) -> Option<Badge> {
        self.board.read(cx).state().badge.clone()
    }

    /// Answer a drill in practice, as solving or missing it on the board does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn answer_drill(
        &mut self,
        item: &kchess_contracts::types::Drill,
        clean: bool,
        cx: &mut Context<Self>,
    ) {
        self.answer_mistake(item, clean, cx);
    }

    /// The positions in practice, as this page last read them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn drills(&self) -> &[kchess_contracts::types::Drill] {
        &self.review.mistakes
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn shown_fen(&self) -> String {
        self.node().fen.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_text(&self, cx: &App) -> String {
        self.engine_status(cx)
    }

    /// The review shown, once it covers the whole main line and is finished, with its summary.
    #[cfg(any(test, feature = "test-support"))]
    pub fn finished_review(
        &self,
        cx: &App,
    ) -> Option<(
        kchess_contracts::types::StoredReview,
        kchess_domain::review::GameAnalysis,
    )> {
        let review = self
            .review(cx)
            .filter(|review| review.complete && review.key == self.mainline_key())?;
        let (analysis, _) = &*self.game_analysis(cx)?;
        Some(((*review).clone(), analysis.clone()))
    }

    /// The delayed save of the open study's chapter, run now.
    #[cfg(any(test, feature = "test-support"))]
    pub fn autosave_for_test(&mut self, cx: &mut Context<Self>) {
        self.persist_study(cx);
    }

    /// A move on the board, as a click would make it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn play_for_test(&mut self, uci: &str, cx: &mut Context<Self>) -> bool {
        self.play(uci, cx)
    }

    /// `text` said clearly, with voice on: as the recognizer's phrase reaches the board.
    #[cfg(any(test, feature = "test-support"))]
    pub fn hear_for_test(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn orientation_for_test(&self) -> Color {
        self.orientation
    }
}

#[cfg(test)]
mod tests;
