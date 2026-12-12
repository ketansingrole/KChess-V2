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
pub(super) use chart::eval_chart;
use kchess_contracts::said::Said;
pub use kchess_ui_board::analysis::{Opening, classification_look, glyph_look};

fn tried_nag(judgment: Judgment) -> i64 {
    match judgment {
        Judgment::Inaccuracy => 6,
        Judgment::Mistake => 2,
        Judgment::Blunder => 4,
    }
}

pub(crate) type Analysed = (GameAnalysis, Vec<Option<Classification>>);
pub(crate) type Chart = (Vec<Option<f64>>, Vec<Option<Judgment>>);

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

#[derive(Clone)]
pub(crate) struct ReviewMark {
    pub index: usize,
    pub color: Color,
    pub classification: Option<Classification>,
    pub tablebase: Option<String>,
}

#[derive(Default)]
pub(crate) struct ReviewState {
    pub origin: Option<GameOrigin>,
    pub shown: String,
    looked_up: String,
    pub request_error: Option<Said>,
    requested: String,
    pub requests: crate::loading::Epoch,
    saved_mistakes: String,
    tried: HashSet<String>,
    pub practice_feedback: Option<Said>,
    pub mistakes: Vec<Drill>,
    pub mistake_answers: crate::loading::Epoch,
    memo: RefCell<ReviewMemo>,
}

pub(crate) type Marks = Rc<HashMap<String, ReviewMark>>;

#[derive(Default)]
struct ReviewMemo {
    analysed: Option<(Rc<StoredReview>, Rc<Analysed>)>,
    marks: Option<(Rc<Analysed>, String, Marks)>,
    mainline: Option<(String, Rc<HashSet<String>>)>,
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
