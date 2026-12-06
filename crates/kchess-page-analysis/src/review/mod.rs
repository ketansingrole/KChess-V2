//! The analysis board's game review: both sides' accuracy, labelled moves, centipawn loss and accuracy by
//! phase, and the evaluation chart. Reviews are the core's (`reviewRequest`); the board shows the
//! review of its main line, or of the game before moves were added to it.

mod actions;
mod chart;
mod data;
mod open;
mod render;

use kchess_contracts::types::{Drill, Judgment, StoredReview};
use kchess_domain::review::{Classification, GameAnalysis};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use shakmaty::Color;

use crate::game::played::GameOrigin;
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
