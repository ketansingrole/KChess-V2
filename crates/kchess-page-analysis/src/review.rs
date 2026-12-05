//! The analysis board's game review: both sides' accuracy, labelled moves, centipawn loss and accuracy by
//! phase, and the evaluation chart. Reviews are the core's (`reviewRequest`); the board shows the
//! review of its main line, or of the game before moves were added to it.

use crate::prefs::ViewPreference;
use kchess_contracts::calls;
use kchess_contracts::check::{Fen, Moves, ReviewKey, Side};
use kchess_contracts::types::{
    Drill, Judgment, MistakeGame, ReviewCurrent, ReviewRequest, ReviewSource, StoredReview,
};
use kchess_domain::review::{Classification, GameAnalysis, PhaseAccuracy};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use serde_json::Number;
use shakmaty::Color;

use super::AnalysisPage;
use crate::core::AppCore;
use crate::game::played::{GameOrigin, PlayedGame};
use crate::game::tree::{moves_of, path_of};
use crate::reviews::ReviewHandle;
use crate::theme::{Palette, judgment_color, radii};
use crate::widgets;
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_ui::icon;
pub use kchess_ui_board::analysis::{Opening, classification_look, glyph_look};

/// The NAG of a review's judgment: ?! dubious, ? mistake, ?? blunder.
fn tried_nag(judgment: Judgment) -> i64 {
    match judgment {
        Judgment::Inaccuracy => 6,
        Judgment::Mistake => 2,
        Judgment::Blunder => 4,
    }
}

/// A review's analysis, and each move's label.
pub(crate) type Analysed = (GameAnalysis, Vec<Option<Classification>>);
/// The evaluation chart: White's chances per position (the start first), and each move's label.
pub(crate) type Chart = (Vec<Option<f64>>, Vec<Option<Judgment>>);

/// What the endgame tablebases say of move `index` of `review`, played by `mover`, when they
/// judged it: what it gave away and the move that kept it ("throws away the win · Ra8 wins").
/// None for a move the engine judged, or one that gave nothing away.
pub(super) fn tablebase_said(review: &StoredReview, index: usize, mover: Color) -> Option<String> {
    let before = review
        .evals
        .get(index)?
        .as_ref()
        .filter(|eval| eval.tablebase)?;
    let after = review.evals.get(index + 1)?.as_ref()?;
    let ours = |cp: Option<f64>| cp.map(|cp| if mover == Color::White { cp } else { -cp });
    let (was, now) = (ours(before.cp)?, ours(after.cp)?);
    let (gave, keeps) = if was >= 1000. && now <= -1000. {
        ("turns the win into a loss", "wins")
    } else if was >= 1000. && now < 1000. {
        ("throws away the win", "wins")
    } else if was == 0. && now <= -1000. {
        ("loses the drawn endgame", "holds the draw")
    } else {
        return None;
    };
    let line: Vec<&str> = review.moves[..index]
        .iter()
        .map(String::as_str)
        .chain(before.best.as_deref())
        .collect();
    let variant = review
        .variant
        .as_deref()
        .and_then(kchess_domain::variant::Variant::from_key)
        .unwrap_or(kchess_domain::variant::Variant::Standard);
    let best = kchess_domain::tree::pv_san(&review.fen, &line, line.len(), variant)
        .into_iter()
        .nth(index)?;
    Some(format!("{gave} · {} {keeps} (tablebase)", best.san))
}

/// What the review says about one main-line move (`ReviewMark`).
#[derive(Clone)]
pub(crate) struct ReviewMark {
    /// The move's index in the game (0 is the first move).
    pub index: usize,
    pub color: Color,
    pub classification: Option<Classification>,
    /// What the endgame tablebases say of a move they judged a mistake (`tablebase_said`).
    pub tablebase: Option<String>,
}

#[derive(Default)]
pub(crate) struct ReviewState {
    /// Where the game on the board came from: its players, your side, its Lichess game. Nothing
    /// for a game set up or typed here.
    pub origin: Option<GameOrigin>,
    /// The review shown: of the main line, or of the game before moves were added to it.
    pub shown: String,
    /// The main line it was last looked up for.
    looked_up: String,
    /// Why the review asked for could not even be queued.
    pub request_error: Option<String>,
    /// Asked for in this visit and not started yet: another review is ahead of it.
    requested: String,
    /// The latest review asked for (`request_review`), until another document takes the board:
    /// a request for the game before, answered after it (a Lichess game is looked up first), put
    /// that game's review, or why it failed, on the new one.
    pub requests: crate::loading::Epoch,
    /// The review whose player's mistakes were saved for practice.
    saved_mistakes: String,
    /// Sides asked for that had nothing to add, by review.
    tried: HashSet<String>,
    pub practice_feedback: Option<String>,
    /// The positions in practice (`MistakeExercise`), as the core keeps them.
    pub mistakes: Vec<Drill>,
    /// The reads of `mistakes` and the writes whose answers carry the whole list: the core
    /// answers them in any order, so only the latest counts. Two drills answered in quick
    /// succession left the first one's list, without the second answer.
    pub mistake_answers: crate::loading::Epoch,
    /// What is worked out from the review shown and the main line, until either changes.
    memo: RefCell<ReviewMemo>,
}

/// The review's verdict on each main-line move, by path.
pub(crate) type Marks = Rc<HashMap<String, ReviewMark>>;

/// What the move list, the board and the review panel work out from the review shown and the
/// main line. Each engine update redraws them, about eight times a second while the engine runs,
/// and working these out again each time copied the review (every move's evaluation and line)
/// several times a frame and joined every main-line path, a cost growing with the square of the
/// game's length. A review is shared by the review store and a changed one is a new `Rc`
/// (`ReviewCache`), so its identity tells whether it changed: two updates can share a
/// millisecond, so its time alone would not.
#[derive(Default)]
struct ReviewMemo {
    /// The review analysed, and its analysis and classifications.
    analysed: Option<(Rc<StoredReview>, Rc<Analysed>)>,
    /// The marks, with the analysis and the main line they were worked out from.
    marks: Option<(Rc<Analysed>, String, Marks)>,
    /// The main line's paths, with the main line they are of.
    mainline: Option<(String, Rc<HashSet<String>>)>,
    /// How many times the marks were worked out (the tests count them).
    #[cfg(any(test, feature = "test-support"))]
    marks_built: usize,
}

impl ReviewState {
    pub(crate) fn new(mistakes: Vec<Drill>) -> ReviewState {
        ReviewState {
            mistakes,
            ..ReviewState::default()
        }
    }
}

impl AnalysisPage {
    /// The main line's moves.
    pub(super) fn mainline(&self) -> Vec<String> {
        moves_of(&self.root.line_end(""))
    }

    /// The same moves from the same start (and in the same variant) share one review.
    pub fn mainline_key(&self) -> String {
        kchess_domain::records::review::review_key(
            &self.root.fen,
            &self.mainline(),
            self.fairy_variant(),
        )
    }

    /// The review shown, shared with the review store: the same `Rc` until it changes.
    pub(super) fn review(&self, cx: &App) -> Option<Rc<StoredReview>> {
        cx.global::<ReviewHandle>()
            .0
            .read(cx)
            .shared(&self.review.shown)
    }

    /// The main line as a path: what the marks and the main line's paths are kept for.
    fn mainline_path(&self) -> String {
        self.root.line_end("")
    }

    /// Every path on the main line (`TreeView::mainline`), worked out once per main line.
    pub(super) fn mainline_paths(&self) -> Rc<HashSet<String>> {
        let line = self.mainline_path();
        let mut memo = self.review.memo.borrow_mut();
        if let Some((known, paths)) = &memo.mainline
            && *known == line
        {
            return paths.clone();
        }
        let moves = moves_of(&line);
        let paths: Rc<HashSet<String>> = Rc::new(
            (1..=moves.len())
                .map(|count| path_of(&moves[..count]))
                .collect(),
        );
        memo.mainline = Some((line, paths.clone()));
        paths
    }

    /// How many times the review's marks were worked out.
    #[cfg(any(test, feature = "test-support"))]
    pub fn review_marks_built(&self) -> usize {
        self.review.memo.borrow().marks_built
    }

    /// Follow the main line's review: the cached one, else the stored one, once looked up.
    pub(super) fn follow_review(&mut self, cx: &mut Context<Self>) {
        let key = self.mainline_key();
        let store = cx.global::<ReviewHandle>().0.clone();
        if store.read(cx).get(&key).is_some() {
            self.review.shown = key.clone();
        }
        // Held back, the core would refuse it: it is asked for once help is lent (the board
        // follows the online state). Asked for and refused, it was never asked for again.
        if key != self.review.looked_up && Self::assistance_allowed(cx) {
            self.review.looked_up = key.clone();
            self.review.request_error = None;
            self.review.requested.clear();
            let moves = self.mainline();
            if store.read(cx).get(&key).is_none() && !moves.is_empty() {
                let found = cx.global::<AppCore>().request(calls::ReviewGet {
                    fen: Fen(self.root.fen.clone()),
                    moves: Moves(moves),
                    variant: self
                        .fairy_variant()
                        .map(|variant| variant.as_str().to_string()),
                });
                let store = store.clone();
                cx.spawn(async move |this, cx| match found.await {
                    Ok(Some(review)) => {
                        this.update(cx, |this, cx| {
                            let shown = review.key.clone();
                            store.update(cx, |store, cx| {
                                store.cache.remember(review);
                                cx.notify();
                            });
                            if this.mainline_key() == key {
                                this.review.shown = shown;
                                this.reviewed(cx);
                            }
                        })
                        .ok();
                    }
                    Ok(None) => {}
                    Err(cause) => crate::log::write(
                        Level::Warn,
                        "review",
                        &format!("loading review failed: {}", cause.message),
                    ),
                })
                .detach();
            }
        }
        let shown = self.review.shown.clone();
        store.update(cx, |store, _| store.pin(&shown));
        self.save_player_mistakes(cx);
    }

    /// The review changed (it streamed in, or another was found): the board's labels follow.
    pub(super) fn reviewed(&mut self, cx: &mut Context<Self>) {
        self.save_player_mistakes(cx);
        self.redraw(cx);
    }

    /// How many main-line moves the review covers (it may be of a shorter or diverging line).
    pub(super) fn reviewed_plies(&self, review: &StoredReview) -> usize {
        review
            .moves
            .iter()
            .zip(&self.mainline())
            .take_while(|(reviewed, played)| reviewed == played)
            .count()
    }

    /// The summary applies: the review is of this main line, or of the start of it.
    pub(super) fn review_whole(&self, review: &StoredReview) -> bool {
        self.reviewed_plies(review) == review.moves.len()
    }

    /// The analysis and classifications of the review shown, worked out once per review.
    pub(super) fn game_analysis(&self, cx: &App) -> Option<Rc<Analysed>> {
        let review = self.review(cx)?;
        if !Self::assistance_allowed(cx) || review.fen != self.root.fen {
            return None;
        }
        let mut memo = self.review.memo.borrow_mut();
        if let Some((known, analysed)) = &memo.analysed
            && Rc::ptr_eq(known, &review)
        {
            return Some(analysed.clone());
        }
        let analysis = kchess_domain::review::analyse(&review).ok()?;
        let classes = kchess_domain::review::classifications(&review).unwrap_or_default();
        let analysed = Rc::new((analysis, classes));
        memo.analysed = Some((review, analysed.clone()));
        Some(analysed)
    }

    /// The review's verdict on each main-line move, by path, worked out once per review and main
    /// line.
    pub(super) fn review_marks(&self, cx: &App) -> Marks {
        let (Some(review), Some(analysed)) = (self.review(cx), self.game_analysis(cx)) else {
            return Rc::default();
        };
        let line = self.mainline_path();
        let mut memo = self.review.memo.borrow_mut();
        if let Some((known, known_line, marks)) = &memo.marks
            && Rc::ptr_eq(known, &analysed)
            && *known_line == line
        {
            return marks.clone();
        }
        #[cfg(any(test, feature = "test-support"))]
        {
            memo.marks_built += 1;
        }
        let (analysis, classes) = &*analysed;
        let mut marks = HashMap::new();
        let mainline = moves_of(&line);
        let mut path = String::new();
        for (index, uci) in mainline
            .iter()
            .enumerate()
            .take(self.reviewed_plies(&review))
        {
            if index > 0 {
                path.push(' ');
            }
            path.push_str(uci);
            let Some(verdict) = analysis.moves.get(index) else {
                break;
            };
            marks.insert(
                path.clone(),
                ReviewMark {
                    index,
                    color: verdict.color,
                    classification: classes.get(index).copied().flatten(),
                    tablebase: verdict
                        .judgment
                        .and_then(|_| tablebase_said(&review, index, verdict.color)),
                },
            );
        }
        let marks = Rc::new(marks);
        memo.marks = Some((analysed.clone(), line, marks.clone()));
        marks
    }

    /// The evaluation chart: White's chances after each reviewed move (the start first), and its
    /// labels.
    pub(super) fn review_chart(&self, cx: &App) -> Option<Chart> {
        let review = self.review(cx)?;
        let analysed = self.game_analysis(cx)?;
        let (analysis, _) = &*analysed;
        let plies = self.reviewed_plies(&review);
        if plies == 0 {
            return None;
        }
        let moves = &analysis.moves[..plies.min(analysis.moves.len())];
        let points = std::iter::once(analysis.start_chances)
            .chain(moves.iter().map(|verdict| verdict.chances))
            .collect();
        let judgments = moves.iter().map(|verdict| verdict.judgment).collect();
        Some((points, judgments))
    }

    /// The board's position along the reviewed main line (0 is the start), or none off it.
    pub(super) fn review_ply(&self, reviewed: usize) -> Option<usize> {
        let moves = moves_of(&self.path);
        if moves.len() > reviewed {
            return None;
        }
        let mainline = self.mainline();
        moves
            .iter()
            .zip(&mainline)
            .all(|(shown, main)| shown == main)
            .then_some(moves.len())
    }

    /// The main-line position after `ply` moves.
    pub(super) fn go_to_ply(&mut self, ply: usize, cx: &mut Context<Self>) {
        let mainline = self.mainline();
        let path = path_of(&mainline[..ply.min(mainline.len())]);
        self.go_to(&path, cx);
    }

    /// The review queue is working on this game.
    pub(super) fn reviewing(&self, cx: &App) -> Option<ReviewCurrent> {
        cx.global::<ReviewHandle>()
            .0
            .read(cx)
            .progress(&self.mainline_key())
            .cloned()
    }

    /// Review the main line now; the engine makes way for it.
    pub(crate) fn request_review(&mut self, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::AnalysisTool(Some("review".into())));
        self.review.request_error = None;
        let moves = self.mainline();
        if moves.is_empty() {
            return;
        }
        self.review.requested = self.mainline_key();
        let turn = self.review.requests.start();
        self.search.stop(false, cx);
        let origin = self.review.origin.clone().unwrap_or_default();
        let request = ReviewRequest {
            fen: self.root.fen.clone(),
            moves,
            // Fairy-Stockfish reviews the other variants.
            variant: self
                .fairy_variant()
                .map(|variant| variant.as_str().to_string()),
            account: origin.game_id.as_ref().and(origin.account.clone()),
            game_id: origin.game_id,
        };
        let asked = cx
            .global::<AppCore>()
            .request(calls::ReviewRequest { request });
        let fallback = self.mainline_key();
        let store = cx.global::<ReviewHandle>().0.clone();
        cx.spawn(async move |this, cx| {
            let asked = asked.await;
            this.update(cx, |this, cx| {
                let current = this.review.requests.is_current(turn);
                match asked {
                    Ok(stored) => {
                        let key = stored.as_ref().map(|stored| stored.key.clone());
                        if let Some(stored) = stored {
                            store.update(cx, |store, cx| {
                                store.cache.remember(stored);
                                cx.notify();
                            });
                        }
                        if current {
                            this.review.shown = key.unwrap_or(fallback);
                        }
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "analysis",
                            &format!("Review request failed: {}", cause.message),
                        );
                        if current {
                            this.review.requested.clear();
                            this.review.request_error = Some(cause.message);
                        }
                    }
                }
                this.reviewed(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn cancel_review(&mut self, cx: &mut Context<Self>) {
        self.review.requested.clear();
        let cancel = cx.global::<AppCore>().request(calls::ReviewCancel {
            key: ReviewKey(self.mainline_key()),
        });
        cx.background_executor()
            .spawn(async move {
                if let Err(cause) = cancel.await {
                    crate::log::write(
                        Level::Warn,
                        "review",
                        &format!("cancelling review failed: {}", cause.message),
                    );
                }
            })
            .detach();
        cx.notify();
    }

    /// Your mistakes in a reviewed game you played are saved for practice once its review is done.
    fn save_player_mistakes(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.review(cx) else {
            return;
        };
        let Some(player) = self
            .review
            .origin
            .as_ref()
            .and_then(|origin| origin.player)
            .map(|player| kchess_domain::color::name(player).to_string())
        else {
            return;
        };
        let key = review.key.clone();
        if !review.complete || !self.review_whole(&review) || self.review.saved_mistakes == key {
            return;
        }
        self.review.saved_mistakes = key.clone();
        let turn = self.review.mistake_answers.start();
        let added = cx.global::<AppCore>().request(calls::AddMistakes {
            review_key: ReviewKey(key),
            color: kchess_domain::color::from_name(&player).map(Side),
        });
        cx.spawn(async move |this, cx| {
            let added = added.await;
            this.update(cx, |this, cx| match added {
                Ok(result) => {
                    if !this.review.mistake_answers.is_current(turn) {
                        return;
                    }
                    this.review.mistakes = result.items;
                    cx.notify();
                }
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "analysis",
                        &format!("Saving your mistakes failed: {}", cause.message),
                    );
                    this.review.saved_mistakes.clear();
                }
            })
            .ok();
        })
        .detach();
    }

    /// This review's positions already in practice, and the sides they are from.
    fn saved_positions(&self, key: &str) -> (usize, HashSet<&'static str>) {
        let prefix = format!("{key}:");
        let items: Vec<&Drill> = self
            .review
            .mistakes
            .iter()
            .filter(|item| item.id.starts_with(&prefix))
            .collect();
        let sides = items
            .iter()
            .map(|item| kchess_domain::color::name(kchess_domain::rules::fen_turn(&item.fen)))
            .collect();
        (items.len(), sides)
    }

    /// The sides whose labelled moves the review puts into practice: yours, or both in a game you
    /// did not play.
    fn practice_sides(&self, analysis: &GameAnalysis) -> Vec<&'static str> {
        let player = self.review.origin.as_ref().and_then(|origin| origin.player);
        let sides = match player {
            Some(player) => vec![player],
            None => vec![Color::White, Color::Black],
        };
        sides
            .into_iter()
            .filter(|color| {
                let side = analysis.side(*color);
                side.inaccuracy + side.mistake + side.blunder > 0
            })
            .map(kchess_domain::color::name)
            .collect()
    }

    /// Save whichever of those sides is not in practice yet, then practise them on the board.
    fn practice_mistakes(&mut self, cx: &mut Context<Self>) {
        let (Some(review), Some(analysed)) = (self.review(cx), self.game_analysis(cx)) else {
            return;
        };
        let (analysis, _) = &*analysed;
        let key = review.key.clone();
        self.review.practice_feedback = None;
        let (_, saved) = self.saved_positions(&key);
        let sides: Vec<&'static str> = self
            .practice_sides(analysis)
            .into_iter()
            .filter(|color| {
                !saved.contains(color) && !self.review.tried.contains(&format!("{key}:{color}"))
            })
            .collect();
        let core = cx.global::<AppCore>().clone();
        cx.spawn(async move |this, cx| {
            let mut failure = None;
            for color in sides {
                let Ok(turn) = this.update(cx, |this, _| this.review.mistake_answers.start())
                else {
                    return;
                };
                match core
                    .request(calls::AddMistakes {
                        review_key: ReviewKey(key.clone()),
                        color: kchess_domain::color::from_name(color).map(Side),
                    })
                    .await
                {
                    Ok(result) => {
                        this.update(cx, |this, _| {
                            if this.review.mistake_answers.is_current(turn) {
                                this.review.mistakes = result.items;
                            }
                            if result.added == 0 {
                                this.review.tried.insert(format!("{key}:{color}"));
                            }
                        })
                        .ok();
                    }
                    Err(cause) => {
                        failure = Some(kchess_ui_app::loading::failure("review", &cause));
                        break;
                    }
                }
            }
            this.update(cx, |this, cx| {
                if let Some(cause) = failure {
                    crate::log::write(
                        Level::Warn,
                        "analysis-review",
                        &format!("Adding mistakes failed: {cause}"),
                    );
                    this.review.practice_feedback = Some(cause);
                } else if this.saved_positions(&key).0 == 0 {
                    this.review.practice_feedback = Some("No verified mistakes to practice".into());
                } else {
                    this.start_practice(&key, cx);
                    // The move list beside the practice card shows the moves around each position.
                    crate::prefs::set(cx, ViewPreference::AnalysisTool(Some("moves".into())));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open a game document on the board, as `opening` says: at a move, facing as it was played,
    /// with where it came from, and reviewed when asked.
    pub fn open_pgn(&mut self, pgn: &str, opening: Opening, cx: &mut Context<Self>) -> bool {
        if !self.load_pgn(pgn, cx) {
            return false;
        }
        if let Some(orientation) = opening.orientation {
            self.orientation = orientation;
        }
        self.review.origin = opening.origin;
        // Its own game, which a database it came from holds, is no novelty against it.
        self.find_novelty(cx);
        self.go_to_ply(opening.ply, cx);
        if opening.review {
            self.request_review(cx);
        }
        true
    }

    /// Open a game a page played or showed, at the move it shows, facing as it does; `review`
    /// reviews it.
    pub(crate) fn open_played(
        &mut self,
        game: &PlayedGame,
        review: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let opening = Opening {
            ply: game.ply.unwrap_or(game.moves.len()),
            orientation: Some(game.orientation),
            origin: Some(game.origin()),
            review,
        };
        let Some(pgn) = game.analysis_pgn() else {
            return false;
        };
        self.open_pgn(&pgn, opening, cx)
    }

    /// Study a puzzle: its solution is the line, each move tried
    /// instead in that attempt a variation beside it marked "Your move", and the solution is
    /// reviewed like a game.
    pub(crate) fn open_puzzle(
        &mut self,
        puzzle: &kchess_contracts::types::Puzzle,
        wrong_moves: &[kchess_contracts::types::PuzzleWrongMove],
        cx: &mut Context<Self>,
    ) -> bool {
        let solution = &puzzle.solution;
        let Ok(pgn) = kchess_domain::pgn::setup_pgn(
            kchess_domain::variant::Variant::Standard,
            &puzzle.fen,
            solution,
            &[],
        ) else {
            return false;
        };
        if !self.load_pgn(&pgn, cx) {
            return false;
        }
        self.tried_labels.clear();
        self.tried_done.clear();
        let mut tried = Vec::new();
        for wrong in wrong_moves {
            let (index, uci) = (wrong.index as usize, wrong.uci.as_str());
            if index > solution.len() || solution.get(index).map(String::as_str) == Some(uci) {
                continue;
            }
            let before = crate::game::tree::path_of(&solution[..index]);
            let fen = self.root.node_at(&before).fen.clone();
            if let Some(path) = self.root.add_move(&before, uci) {
                self.root.node_at_mut(&path).comments = Some(vec!["Your move".into()]);
                tried.push((path, fen, uci.to_string()));
            }
        }
        self.orientation = kchess_domain::rules::fen_turn(&puzzle.fen);
        self.review.origin = None;
        self.go_to_ply(0, cx);
        self.request_review(cx);
        self.changed(cx);
        let start = self.root.fen.clone();
        for (path, fen, uci) in tried {
            self.label_tried(start.clone(), path, fen, uci, cx);
        }
        true
    }

    /// Judge a move tried instead of the puzzle's solution from the position before it, and label
    /// its variation (?!, ?, ??) once that review is done. Without an engine the move stays marked
    /// as yours, unlabelled.
    fn label_tried(
        &mut self,
        start: String,
        path: String,
        fen: String,
        uci: String,
        cx: &mut Context<Self>,
    ) {
        let asked = cx.global::<AppCore>().request(calls::ReviewRequest {
            request: ReviewRequest {
                fen,
                moves: vec![uci],
                variant: None,
                game_id: None,
                account: None,
            },
        });
        let store = cx.global::<ReviewHandle>().0.clone();
        cx.spawn(async move |this, cx| {
            let stored = match asked.await {
                Ok(Some(stored)) => stored,
                Ok(None) => return,
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "puzzle-analysis",
                        &format!("Judging a tried move failed: {}", cause.message),
                    );
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if this.apply_tried(&start, &path, &stored, cx) {
                    return;
                }
                let key = stored.key.clone();
                store.update(cx, |store, cx| {
                    store.cache.remember(stored);
                    cx.notify();
                });
                let watching = cx.observe(&store, move |this, store, cx| {
                    let Some(review) = store.read(cx).get(&key).cloned() else {
                        return;
                    };
                    // Once labelled, the move is done; its subscription goes with the next puzzle.
                    this.apply_tried(&start, &path, &review, cx);
                });
                this.tried_labels.push(watching);
            })
            .ok();
        })
        .detach();
    }

    /// Label the tried move at `path` from its completed review; false while it is not complete.
    fn apply_tried(
        &mut self,
        start: &str,
        path: &str,
        review: &StoredReview,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.tried_done.iter().any(|done| done == path) {
            return true;
        }
        if !review.complete {
            return false;
        }
        self.tried_done.push(path.to_string());
        let judgment = kchess_domain::review::analyse(review)
            .ok()
            .and_then(|analysis| analysis.moves.first()?.judgment);
        // The board still holds this puzzle and the variation was not deleted.
        let held =
            self.root.fen == start && self.root.nodes_along(path).len() == moves_of(path).len() + 1;
        if let (Some(nag), true) = (judgment.map(tried_nag), held) {
            let node = self.root.node_at_mut(path);
            node.nags = super::notes::with_glyph(node.nags.as_deref(), Some(nag));
            self.redraw(cx);
            self.schedule_save(cx);
            cx.notify();
        }
        true
    }

    /// Practise a reviewed game's positions on the board: `game` is a
    /// `MistakeGame`, `items` the positions in practice. A game already on the board is kept as
    /// it is, variations and all.
    pub(crate) fn practise_game(
        &mut self,
        game: &MistakeGame,
        items: Vec<Drill>,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = game.key.clone();
        if self.mainline_key() != key {
            let headers: Vec<(&str, &str)> = [("White", &game.white), ("Black", &game.black)]
                .into_iter()
                .filter_map(|(header, name)| Some((header, name.as_deref()?)))
                .collect();
            let pgn = crate::game::setup_pgn(
                &kchess_domain::variant::Setup::standard_at(game.fen.clone()),
                &game.moves,
                &headers,
            );
            let Some(pgn) = pgn else {
                return false;
            };
            if !self.load_pgn(&pgn, cx) {
                return false;
            }
            self.review.origin = Some(GameOrigin {
                white: game.white.clone(),
                black: game.black.clone(),
                player: game.player,
                game_id: game.game_id.clone(),
                account: game.account.clone(),
                database: None,
            });
        }
        self.review.mistake_answers.invalidate();
        self.review.mistakes = items;
        self.start_practice(&key, cx);
        crate::prefs::set(cx, ViewPreference::AnalysisTool(Some("moves".into())));
        true
    }

    /// The players' names: from where the game came from, or else its PGN headers.
    pub(super) fn player_name(&self, color: Color) -> String {
        self.review
            .origin
            .as_ref()
            .and_then(|origin| origin.name(color))
            .map(str::to_string)
            .or_else(|| {
                let header = self.header(if color == Color::White {
                    "White"
                } else {
                    "Black"
                });
                (!header.is_empty()).then_some(header)
            })
            .unwrap_or_else(|| {
                if color == Color::White {
                    "White"
                } else {
                    "Black"
                }
                .into()
            })
    }

    /// Jump to the next move of `color` with this label, after the one on the board (wrapping).
    fn next_labelled(&mut self, color: Color, label: Classification, cx: &mut Context<Self>) {
        let marks = self.review_marks(cx);
        let mut indices: Vec<usize> = marks
            .values()
            .filter(|mark| mark.color == color && mark.classification == Some(label))
            .map(|mark| mark.index)
            .collect();
        indices.sort_unstable();
        let from = self
            .review(cx)
            .and_then(|review| self.review_ply(self.reviewed_plies(&review)))
            .unwrap_or(0);
        if let Some(index) = indices
            .iter()
            .find(|index| **index + 1 > from)
            .or(indices.first())
        {
            self.go_to_ply(index + 1, cx);
        }
    }

    pub(super) fn render_review(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let key = self.mainline_key();
        let review = self.review(cx);
        let store = cx.global::<ReviewHandle>().0.read(cx);
        let progress = store.progress(&key).cloned();
        let failure = store
            .failure(&key)
            .or_else(|| self.review.request_error.clone());
        let complete = review
            .as_ref()
            .is_some_and(|review| review.complete && self.review_whole(review));
        let queued =
            self.review.requested == key && progress.is_none() && !complete && failure.is_none();
        let can_review = self.can_review();
        let reviewed = review
            .as_ref()
            .map_or(0, |review| self.reviewed_plies(review));
        let source = review_source(review.as_deref(), reviewed, progress.is_some());
        let start = (progress.is_none() && !queued && !complete).then_some(
            if review.is_some() && reviewed > 0 {
                "Finish review"
            } else {
                "Review game"
            },
        );
        let head = review_head(
            source,
            progress.is_some() || queued,
            start,
            can_review,
            palette,
            cx,
        );
        let progress_row = progress
            .as_ref()
            .map(|current| progress_row(current, palette));
        let analysis = self.game_analysis(cx);
        let marks = self.review_marks(cx);
        let table = review
            .as_ref()
            .filter(|review| self.review_whole(review))
            .zip(analysis.as_ref())
            .map(|(review, analysed)| {
                let (analysis, _) = &**analysed;
                self.render_review_table(review, analysis, &marks, cx, palette)
            });
        let can_practice = complete
            && self.practice.is_none()
            && analysis
                .as_deref()
                .is_some_and(|(analysis, _)| self.mistakes_to_practice(&key, analysis));
        let chart = self.review_chart(cx).map(|(points, judgments)| {
            let current = review
                .as_ref()
                .and_then(|review| self.review_ply(self.reviewed_plies(review)));
            eval_chart(points, judgments, current, cx.entity().downgrade(), palette)
        });
        v_flex()
            .gap(px(8.))
            .child(head)
            .children(progress_row)
            .when(progress.is_none() && queued, |panel| {
                panel.child(review_note(
                    "Waiting for another review to finish…".into(),
                    false,
                    palette,
                ))
            })
            .when(progress.is_none() && !queued, |panel| {
                panel.children(
                    failure
                        .clone()
                        .map(|failure| review_note(failure, true, palette)),
                )
            })
            .children(table)
            .children(self.render_moment(cx, palette))
            .when(can_practice, |panel| {
                panel.child(self.practice_mistakes_button(cx))
            })
            .children(
                self.review
                    .practice_feedback
                    .clone()
                    .map(|text| review_note(text, false, palette)),
            )
            .when(self.practice.is_none(), |panel| panel.children(chart))
            // Not while the engine's status is still asked.
            .when(
                review.is_none() && !can_review && self.engine_ready.is_some(),
                |panel| {
                    panel.child(review_note(
                        "Set up Stockfish in Settings to review games".into(),
                        false,
                        palette,
                    ))
                },
            )
            .into_any_element()
    }

    /// Whether a review can start: with a local engine, or from Lichess's analysis of a
    /// Lichess game, which needs none.
    fn can_review(&self) -> bool {
        self.engine_ready()
            || self
                .review
                .origin
                .as_ref()
                .and_then(|origin| origin.game_id.as_deref())
                .is_some_and(|id| !kchess_domain::chesscom::is_game_id(id))
    }

    /// Whether the reviewed game has saved positions or a side not yet practised.
    fn mistakes_to_practice(&self, key: &str, analysis: &GameAnalysis) -> bool {
        let (count, _) = self.saved_positions(key);
        count > 0
            || self
                .practice_sides(analysis)
                .iter()
                .any(|color| !self.review.tried.contains(&format!("{key}:{color}")))
    }

    /// Practice the game's mistakes, once the review is done.
    fn practice_mistakes_button(&self, cx: &Context<Self>) -> Button {
        Button::new("practice-review-mistakes")
            .outline()
            .w_full()
            .icon(icon("target"))
            .label(
                if self
                    .review
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.player.is_some())
                {
                    "Practice your mistakes"
                } else {
                    "Practice mistakes"
                },
            )
            .on_click(cx.listener(|this, _, _, cx| this.practice_mistakes(cx)))
    }

    /// The inaccuracy, mistake or blunder on the board: why, and the way to ask for more.
    fn render_moment(&self, cx: &App, palette: &Palette) -> Option<AnyElement> {
        if self.practice.is_some() {
            return None;
        }
        let review = self.review(cx)?;
        let ply = self.review_ply(self.reviewed_plies(&review))?;
        let index = ply.checked_sub(1)?;
        let analysed = self.game_analysis(cx)?;
        analysed.0.moves.get(index)?.judgment?;
        let moment = kchess_domain::coach::review_moment(&review, index)?;
        let (reason, moment) = (moment.reason, moment.request);
        let request = kchess_contracts::types::AiRequest {
            kind: kchess_contracts::types::AiKind::Move,
            fen: moment.fen,
            played: Some(moment.played),
            moves: Vec::new(),
            best: moment.best,
            refutation: moment.refutation,
            mate_before: moment.mate_before.map(f64::from),
            mate_after: moment.mate_after.map(f64::from),
        };
        Some(
            v_flex()
                .gap(px(6.))
                .children(reason.map(|reason| div().text_size(px(13.)).child(reason)))
                .children(crate::ai::explain_block(
                    "review",
                    "Explain",
                    &self.explainer,
                    request,
                    self.orientation,
                    None,
                    cx,
                    palette,
                ))
                .into_any_element(),
        )
    }

    fn render_review_table(
        &self,
        review: &StoredReview,
        analysis: &GameAnalysis,
        marks: &HashMap<String, ReviewMark>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let names = h_flex()
            .items_end()
            .child(div().flex_1())
            .children(SIDES.map(|color| {
                table_cell(
                    v_flex()
                        .items_center()
                        .gap(px(4.))
                        .max_w_full()
                        .child(widgets::side_dot(color))
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_size(px(13.))
                                .child(self.player_name(color)),
                        )
                        .into_any_element(),
                )
            }));
        let accuracy = h_flex()
            .pb(px(6.))
            .child(table_label("Accuracy".into(), Some(palette.text), palette))
            .children(SIDES.map(|color| {
                table_cell(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(percent(
                            analysis
                                .side(color)
                                .accuracy
                                .as_ref()
                                .and_then(Number::as_f64),
                        ))
                        .into_any_element(),
                )
            }));
        let acpl = h_flex()
            .pb(px(6.))
            .child(table_label("Avg. centipawn loss".into(), None, palette))
            .children(SIDES.map(|color| {
                table_cell(
                    div()
                        .child(
                            analysis
                                .side(color)
                                .acpl
                                .as_ref()
                                .and_then(Number::as_f64)
                                .map_or_else(|| "—".to_string(), |acpl| acpl.to_string()),
                        )
                        .into_any_element(),
                )
            }));
        let phase_rows = phase_rows(review, palette);
        let group = |rows: Vec<AnyElement>| {
            v_flex()
                .pt(px(6.))
                .gap(px(4.))
                .border_t_1()
                .border_color(palette.border)
                .children(rows)
        };
        v_flex()
            .gap(px(4.))
            .child(names)
            .child(accuracy)
            .child(group(
                count_rows(analysis, marks, palette, cx)
                    .into_iter()
                    .chain(std::iter::once(acpl.into_any_element()))
                    .collect(),
            ))
            .when(!phase_rows.is_empty(), |table| {
                table.child(group(phase_rows))
            })
            .into_any_element()
    }
}

/// The review's source when it is not this device's full review.
fn review_source(
    review: Option<&StoredReview>,
    reviewed: usize,
    reviewing: bool,
) -> Option<&'static str> {
    match review {
        Some(review) if reviewed > 0 => {
            if review.source == ReviewSource::Lichess {
                Some("From Lichess")
            } else if !review.complete && !reviewing {
                Some("Partly reviewed")
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The review's title, its source, and Stop or Review game.
fn review_head(
    source: Option<&'static str>,
    stop: bool,
    start: Option<&'static str>,
    can_review: bool,
    palette: &Palette,
    cx: &Context<AnalysisPage>,
) -> Div {
    h_flex()
        .gap(px(8.))
        .min_h(px(24.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child("Game review"),
        )
        .children(source.map(|source| {
            div()
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .child(source)
        }))
        .child(div().flex_1())
        .when(stop, |head| {
            head.child(
                Button::new("review-stop")
                    .ghost()
                    .small()
                    .icon(icon("square"))
                    .label("Stop")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_review(cx))),
            )
        })
        .when_some(start, |head, start| {
            head.child(
                Button::new("review-start")
                    .primary()
                    .small()
                    .icon(icon("chart-line"))
                    .label(start)
                    .tooltip(if can_review {
                        "Label each move and score both sides"
                    } else {
                        "Stockfish is needed"
                    })
                    .disabled(!can_review)
                    .on_click(cx.listener(|this, _, _, cx| this.request_review(cx))),
            )
        })
}

/// A line of the review's state, in the error colour when it went wrong.
fn review_note(text: String, error: bool, palette: &Palette) -> Div {
    div()
        .text_size(px(12.))
        .text_color(if error {
            palette.error
        } else {
            palette.text_muted
        })
        .child(text)
}

/// The review's progress bar.
fn progress_row(current: &kchess_contracts::types::ReviewCurrent, palette: &Palette) -> Div {
    let done = current.done as f64;
    let total = (current.total as f64).max(1.);
    h_flex()
        .gap(px(8.))
        .text_size(px(11.))
        .text_color(palette.text_muted)
        .child("Reviewing…")
        .child(
            div()
                .flex_1()
                .h(px(6.))
                .rounded_full()
                .bg(palette.accented)
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(palette.primary)
                        .w(relative((done / total).clamp(0., 1.) as f32)),
                ),
        )
}

/// The two sides, in the review table's column order.
const SIDES: [Color; 2] = [Color::White, Color::Black];

/// A percentage, or a dash when there is none.
fn percent(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_string(), |value| format!("{value}%"))
}

/// How many brilliant moves a side played.
fn brilliant(marks: &HashMap<String, ReviewMark>, color: Color) -> usize {
    marks
        .values()
        .filter(|mark| {
            mark.color == color && mark.classification == Some(Classification::Brilliant)
        })
        .count()
}

/// A review table row's title.
fn table_label(text: String, color: Option<Hsla>, palette: &Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color.unwrap_or(palette.text_muted))
        .child(text)
}

/// One side's column in a review table row.
fn table_cell(content: AnyElement) -> Div {
    div()
        .w(relative(0.33))
        .flex()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .child(content)
}

/// Each side's count of inaccuracies, mistakes and blunders (and brilliant moves, when
/// there are any); a count goes to that side's next such move.
fn count_rows(
    analysis: &GameAnalysis,
    marks: &HashMap<String, ReviewMark>,
    palette: &Palette,
    cx: &Context<AnalysisPage>,
) -> Vec<AnyElement> {
    let dark = palette.dark;
    [
        (Classification::Brilliant, "Brilliant"),
        (Classification::Inaccuracy, "Inaccuracies"),
        (Classification::Mistake, "Mistakes"),
        (Classification::Blunder, "Blunders"),
    ]
    .into_iter()
    // Brilliant moves are rare: their row shows only when there is one.
    .filter(|(kind, _)| {
        *kind != Classification::Brilliant || SIDES.iter().any(|color| brilliant(marks, *color) > 0)
    })
    .map(|(kind, title)| {
        let (_, _, color) = classification_look(kind.as_str(), dark);
        h_flex()
            .child(table_label(title.into(), Some(color), palette))
            .children(SIDES.map(|side| {
                let counts = analysis.side(side);
                let count = match kind {
                    Classification::Inaccuracy => counts.inaccuracy as usize,
                    Classification::Mistake => counts.mistake as usize,
                    Classification::Blunder => counts.blunder as usize,
                    _ => brilliant(marks, side),
                };
                table_cell(
                    div()
                        .id(SharedString::from(format!(
                            "count-{}-{side:?}",
                            kind.as_str()
                        )))
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(format!("Next {title}: {count}"))
                        .min_w(px(30.))
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(radii::SMALL)
                        .flex()
                        .justify_center()
                        .when(count > 0, |button| {
                            button
                                .text_color(color)
                                .cursor_pointer()
                                .pressable(palette)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.next_labelled(side, kind, cx)
                                }))
                        })
                        .when(count == 0, |button| {
                            button
                                .text_color(palette.dimmed)
                                .font_weight(FontWeight::NORMAL)
                        })
                        .child(count.to_string())
                        .into_any_element(),
                )
            }))
            .into_any_element()
    })
    .collect()
}

/// Each side's accuracy in the opening, middlegame and endgame, for the phases the game had.
fn phase_rows(review: &StoredReview, palette: &Palette) -> Vec<AnyElement> {
    let phases = kchess_domain::review::phases(review).unwrap_or_default();
    [
        (
            "Opening",
            (|p| p.opening) as fn(&PhaseAccuracy) -> Option<f64>,
        ),
        ("Middlegame", |p| p.middlegame),
        ("Endgame", |p| p.endgame),
    ]
    .into_iter()
    .filter(|(_, figure)| {
        SIDES
            .iter()
            .any(|color| figure(phases.side(*color)).is_some())
    })
    .map(|(title, figure)| {
        h_flex()
            .child(table_label(title.into(), None, palette))
            .children(SIDES.map(|color| {
                table_cell(
                    div()
                        .child(percent(figure(phases.side(color))))
                        .into_any_element(),
                )
            }))
            .into_any_element()
    })
    .collect()
}

/// The game's evaluation over time, Lichess-style. White's winning chances fill
/// from the bottom, the review's labels sit on the curve, and a click goes to that move.
pub(super) fn eval_chart(
    points: Vec<Option<f64>>,
    judgments: Vec<Option<Judgment>>,
    current: Option<usize>,
    page: WeakEntity<AnalysisPage>,
    palette: &Palette,
) -> impl IntoElement {
    let (primary, dark) = (palette.primary, palette.dark);
    let count = points.len();
    let bounds_cell = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let measured = bounds_cell.clone();
    div()
        .id("eval-chart")
        .role(Role::Image)
        .aria_label("Evaluation chart")
        .w_full()
        .h(px(64.))
        .rounded(radii::BOX)
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |event, _, cx| {
            let bounds = bounds_cell.get();
            let width = bounds.size.width.as_f32();
            if width <= 0. || count < 2 {
                return;
            }
            let ratio = ((event.position().x - bounds.origin.x).as_f32() / width).clamp(0., 1.);
            let ply = (ratio * (count - 1) as f32).round() as usize;
            page.update(cx, |page, cx| page.go_to_ply(ply, cx)).ok();
        })
        .child(
            canvas(
                move |bounds, _, _| measured.set(bounds),
                move |bounds, (), window, _| {
                    paint_eval_chart(bounds, window, &points, &judgments, current, primary, dark);
                },
            )
            .size_full(),
        )
}

/// Paints the evaluation chart: White's area, the middle line, the current move and the
/// review's labels.
fn paint_eval_chart(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    points: &[Option<f64>],
    judgments: &[Option<Judgment>],
    current: Option<usize>,
    primary: Hsla,
    dark: bool,
) {
    let count = points.len();
    // GPUI clips the canvas to a rectangle, so the chart rounds its own corners.
    let corner = radii::BOX;
    window.paint_quad(fill(bounds, rgb(0x403d39)).corner_radii(corner));
    if count < 2 {
        return;
    }
    let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    // Kept off the edges so a dot for a won position stays whole.
    let pad = 4.;
    let x = |index: usize| bounds.origin.x + px(width * index as f32 / (count - 1) as f32);
    let y = |chances: f64| {
        bounds.origin.y + px(pad + ((1. - chances as f32) / 2.) * (height - 2. * pad))
    };
    paint_white_area(window, bounds, points, &x, &y);
    let middle = bounds.origin.y + px(height / 2.);
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.origin.x, middle),
            size(bounds.size.width, px(1.)),
        ),
        rgba(0xd64f008c),
    ));
    if let Some(current) = current {
        // Within a corner's reach of a side, the line stops at the rounded edge.
        let near = (x(current) - bounds.origin.x)
            .min(bounds.right() - x(current))
            .max(px(0.));
        let inset = if near < corner {
            let (r, d) = (corner.as_f32(), (corner - near).as_f32());
            px(r - (r * r - d * d).max(0.).sqrt())
        } else {
            px(0.)
        };
        window.paint_quad(fill(
            Bounds::new(
                point(x(current) - px(1.), bounds.origin.y + inset),
                size(px(2.), bounds.size.height - inset * 2.),
            ),
            primary,
        ));
    }
    for (move_index, judgment) in judgments.iter().enumerate() {
        let (Some(judgment), Some(Some(chances))) = (judgment, points.get(move_index + 1)) else {
            continue;
        };
        let center = point(x(move_index + 1), y(*chances));
        let radius = px(3.2);
        window.paint_quad(
            fill(
                Bounds::new(
                    point(center.x - radius, center.y - radius),
                    size(radius * 2., radius * 2.),
                ),
                judgment_color(judgment.as_str(), dark),
            )
            .corner_radii(radius)
            .border_widths(px(1.))
            .border_color(rgb(0x403d39)),
        );
    }
}

/// White's area of the evaluation chart, one shape per run of known positions.
fn paint_white_area(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    points: &[Option<f64>],
    x: &dyn Fn(usize) -> Pixels,
    y: &dyn Fn(f64) -> Pixels,
) {
    let count = points.len();
    let corner = radii::BOX;
    let mut index = 0;
    while index < count {
        if points[index].is_none() {
            index += 1;
            continue;
        }
        let start = index;
        while index < count && points[index].is_some() {
            index += 1;
        }
        if index - start < 2 {
            continue;
        }
        let mut area = PathBuilder::fill();
        let bottom = bounds.bottom();
        if start == 0 {
            let left = bounds.origin.x;
            area.move_to(point(left + corner, bottom));
            area.curve_to(point(left, bottom - corner), point(left, bottom));
        } else {
            area.move_to(point(x(start), bottom));
        }
        for (at, chances) in points.iter().enumerate().take(index).skip(start) {
            area.line_to(point(x(at), y(chances.unwrap_or(0.))));
        }
        if index == count {
            let right = bounds.right();
            area.line_to(point(right, bottom - corner));
            area.curve_to(point(right - corner, bottom), point(right, bottom));
        } else {
            area.line_to(point(x(index - 1), bottom));
        }
        area.close();
        if let Ok(path) = area.build() {
            window.paint_path(path, rgb(0xf2f0ea));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{tablebase_said, tried_nag};
    use kchess_contracts::types::Judgment;
    use kchess_domain::records::review::{ReviewEval, ReviewSource, StoredReview};
    use kchess_domain::trainer::analysis_tree::move_glyph;
    use shakmaty::Color;

    /// A rook ending with `turn` to move.
    fn rook_ending(turn: &str) -> String {
        format!("8/8/8/8/8/2k5/8/R3K3 {turn} - - 0 1")
    }

    /// A review of one move from `fen`, the tables' move there `best`, scored `before` and `after`
    /// (White's side) by the tables when `tablebase`.
    fn reviewed(fen: &str, best: &str, before: f64, after: f64, tablebase: bool) -> StoredReview {
        let eval = |cp: f64, best: Option<&str>| {
            Some(ReviewEval {
                cp: Some(cp),
                best: best.map(str::to_string),
                tablebase,
                ..ReviewEval::default()
            })
        };
        StoredReview {
            key: "k".into(),
            fen: fen.into(),
            moves: vec!["a1a2".into()],
            source: ReviewSource::Local,
            engine: None,
            evals: vec![eval(before, Some(best)), eval(after, None)],
            depth: 20,
            complete: true,
            updated_at: 0,
            game_id: None,
            judgments: None,
            accuracy: None,
            variant: None,
            rest: Default::default(),
        }
    }

    #[test]
    fn the_tables_say_a_won_ending_turned_into_a_loss() {
        let review = reviewed(&rook_ending("w"), "e1e2", 1000., -1000., true);
        assert_eq!(
            tablebase_said(&review, 0, Color::White).as_deref(),
            Some("turns the win into a loss · Ke2 wins (tablebase)")
        );
    }

    #[test]
    fn the_tables_say_a_drawn_ending_was_lost_and_the_move_that_held_it() {
        let review = reviewed(&rook_ending("w"), "e1e2", 0., -1000., true);
        assert_eq!(
            tablebase_said(&review, 0, Color::White).as_deref(),
            Some("loses the drawn endgame · Ke2 holds the draw (tablebase)")
        );
    }

    #[test]
    fn blacks_moves_are_judged_from_blacks_side() {
        let review = reviewed(&rook_ending("b"), "c3d3", -1000., 0., true);
        assert_eq!(
            tablebase_said(&review, 0, Color::Black).as_deref(),
            Some("throws away the win · Kd3 wins (tablebase)")
        );
        // The same scores are Black's loss getting better: nothing was given away.
        assert_eq!(tablebase_said(&review, 0, Color::White), None);
    }

    #[test]
    fn the_tables_say_nothing_of_a_move_that_kept_the_result() {
        for (before, after) in [(1000., 1000.), (0., 0.), (-1000., -1000.), (0., 1000.)] {
            let review = reviewed(&rook_ending("w"), "e1e2", before, after, true);
            assert_eq!(
                tablebase_said(&review, 0, Color::White),
                None,
                "{before} → {after}"
            );
        }
    }

    #[test]
    fn a_move_the_engine_judged_is_not_the_tables_to_explain() {
        let review = reviewed(&rook_ending("w"), "e1e2", 1000., -1000., false);
        assert_eq!(tablebase_said(&review, 0, Color::White), None);
        let tables = reviewed(&rook_ending("w"), "e1e2", 1000., -1000., true);
        assert_eq!(tablebase_said(&tables, 1, Color::White), None);
    }

    /// A tried move is labelled as the app labels it, and
    /// the glyph the rules give that NAG is the one the move list shows.
    #[test]
    fn a_judged_tried_move_gets_its_glyph() {
        for (judgment, glyph) in [
            (Judgment::Inaccuracy, "?!"),
            (Judgment::Mistake, "?"),
            (Judgment::Blunder, "??"),
        ] {
            let shown = move_glyph(&[tried_nag(judgment) as f64]).unwrap();
            assert_eq!(shown.glyph, glyph, "{judgment:?}");
        }
    }
}
