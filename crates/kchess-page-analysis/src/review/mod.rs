//! The analysis board's game review: both sides' accuracy, labelled moves, centipawn loss and accuracy by
//! phase, and the evaluation chart. Reviews are the core's (`reviewRequest`); the board shows the
//! review of its main line, or of the game before moves were added to it.

mod actions;
mod chart;
mod data;
mod open;
mod render;

use kchess_contracts::types::{Drill, Judgment, Named, StoredReview};
use kchess_domain::review::{Classification, GameAnalysis};
use kchess_ui::text;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use shakmaty::Color;

use crate::game::played::GameOrigin;
use kchess_contracts::said::Said;
pub(super) use chart::eval_chart;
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
    let said: fn(&str) -> String = if was >= 1000. && now <= -1000. {
        |san| text::analysis::tablebase_turns_the_win_into_a_loss(san)
    } else if was >= 1000. && now < 1000. {
        |san| text::analysis::tablebase_throws_away_the_win(san)
    } else if was == 0. && now <= -1000. {
        |san| text::analysis::tablebase_loses_the_drawn_endgame(san)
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
        .as_ref()
        .and_then(Named::known)
        .unwrap_or(kchess_domain::variant::Variant::Standard);
    let best = kchess_domain::tree::pv_san(&review.fen, &line, line.len(), variant)
        .into_iter()
        .nth(index)?;
    Some(said(&best.san))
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
    pub practice_feedback: Option<Said>,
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
