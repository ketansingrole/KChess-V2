//! A game review as stored, the key it is stored under, and which games get one.

use serde::{Deserialize, Serialize};

use crate::named::Named;
use crate::variant::Variant;

crate::union!(#[doc = "Severity of a move mistake in review."] Judgment {
    Inaccuracy = "inaccuracy",
    Mistake = "mistake",
    Blunder = "blunder",
});
crate::union!(#[doc = "Where a game review came from."] ReviewSource { Lichess = "lichess", Local = "local" });

/// One position of a reviewed game: its score from White's side and the engine's choice there.
/// A checkmated position is `mate: 0` (the side to move has lost).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewEval {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate: Option<f64>,
    /// The engine's move in this position (UCI), and the line it expects after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pv: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// The endgame tablebases' verdict, not the engine's: `cp` is 1000 or -1000 for a win or a
    /// loss and 0 for a draw, and `best` is the tables' move.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tablebase: bool,
}

/// Lichess's accuracy figures, as Lichess sent them (`87`, `64.5`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewAccuracy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black: Option<serde_json::Number>,
}

/// A game's review as stored: the raw scores; labels and accuracy are worked out from them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoredReview {
    /// The same moves from the same start share one review.
    pub key: String,
    pub fen: String,
    /// UCI, from `fen`.
    pub moves: Vec<String>,
    pub source: ReviewSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// Index 0 is the starting position, index i the position after move i; null until analysed.
    pub evals: Vec<Option<ReviewEval>>,
    /// Depth the local analysis aims for; 0 for Lichess's analysis.
    pub depth: u32,
    pub complete: bool,
    pub updated_at: i64,
    /// The Lichess game it belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    /// Lichess's own label for each move (index i is move i+1), when Lichess did the analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judgments: Option<Vec<Option<Judgment>>>,
    /// Lichess's own accuracy figures, when Lichess did the analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<ReviewAccuracy>,
    /// A variant game's variant, which Fairy-Stockfish reviews, by its Lichess key. A key this
    /// release does not play (or the empty one) is kept as it was stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Named<Variant>>,
    /// What another release stored beside these, kept as it was and never read.
    #[serde(flatten)]
    pub rest: Unread,
}

/// Fields a later release stored that this one does not know: written back as they were read,
/// and never read by key here, so JSON is their type.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Unread(serde_json::Map<String, serde_json::Value>);

impl Unread {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One player's side of a review. Figures keep the form they were stored in (`100` when read
/// back, `100.0` when just worked out).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSide {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<serde_json::Number>,
    /// Average centipawn loss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acpl: Option<serde_json::Number>,
    pub inaccuracy: u32,
    pub mistake: u32,
    pub blunder: u32,
}

/// What the game list shows for a reviewed game.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSummary {
    pub key: String,
    pub source: ReviewSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    pub complete: bool,
    pub white: ReviewSide,
    pub black: ReviewSide,
}

/// Lichess speeds of standard chess; variants are not reviewed.
const STANDARD_PERFS: &[&str] = crate::perf::SPEEDS;

/// The key a review of `moves` (UCI) from `fen` is stored under. A game of a variant not played
/// by standard rules has a key that names it: the same moves are another game in Atomic.
pub fn review_key<S: AsRef<str>>(fen: &str, moves: &[S], variant: Option<Variant>) -> String {
    let moves: Vec<&str> = moves.iter().map(AsRef::as_ref).collect();
    match variant {
        Some(variant) if !variant.standard_rules() => {
            cyrb53(&format!("{}|{fen}", variant.as_str()), &moves.join(" "))
        }
        _ => cyrb53(fen, &moves.join(" ")),
    }
}

/// Whether a review is made for games of this Lichess perf: the standard speeds only.
pub fn is_reviewable_perf(perf: &str) -> bool {
    STANDARD_PERFS.contains(&perf)
}

/// cyrb53 of `fen|moves`, over UTF-16 code units, as 16 hex digits.
fn cyrb53(fen: &str, moves: &str) -> String {
    let text = format!("{fen}|{moves}");
    let mut h1 = 0xdeadbeefu32 as i32;
    let mut h2 = 0x41c6ce57u32 as i32;
    for unit in text.encode_utf16() {
        let code = i32::from(unit);
        h1 = (h1 ^ code).wrapping_mul(2_654_435_761u32 as i32);
        h2 = (h2 ^ code).wrapping_mul(1_597_334_677u32 as i32);
    }
    h1 = (h1 ^ shr(h1, 16)).wrapping_mul(2_246_822_507u32 as i32)
        ^ (h2 ^ shr(h2, 13)).wrapping_mul(3_266_489_909u32 as i32);
    h2 = (h2 ^ shr(h2, 16)).wrapping_mul(2_246_822_507u32 as i32)
        ^ (h1 ^ shr(h1, 13)).wrapping_mul(3_266_489_909u32 as i32);
    format!("{:08x}{:08x}", h2 as u32, h1 as u32)
}

/// JavaScript's `x >>> n` read back as the signed 32-bit value `^` works on.
fn shr(x: i32, n: u32) -> i32 {
    ((x as u32) >> n) as i32
}

/// A score: centipawns or mate in moves, from White's side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Score {
    Cp(f64),
    Mate(f64),
}

/// The score of a finished game's last position: checkmate is lost for the side to move, a
/// variant won by the side to move (`won`, Antichess) is mate for it, the rest drawn.
pub fn end_eval(end: &str, turn: &str) -> Score {
    match end {
        "won" => Score::Mate(if turn == "white" { 1.0 } else { -1.0 }),
        "checkmate" => Score::Mate(0.0),
        _ => Score::Cp(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A review's variant reads as the variant its key names and writes back as the same key;
    /// a key KChess does not play, or the empty one, is kept as it was stored.
    #[test]
    fn a_review_keeps_its_variant_key() {
        let stored = |variant: Option<&str>| {
            let mut review = json!({
                "key": "k", "fen": "8/8/8/8/8/8/8/K6k w - - 0 1", "moves": [], "source": "local",
                "evals": [null], "depth": 18, "complete": false, "updatedAt": 1,
            });
            if let Some(variant) = variant {
                review["variant"] = json!(variant);
            }
            let read: StoredReview = serde_json::from_value(review.clone()).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), review);
            read.variant
        };
        for variant in Variant::ALL {
            let read = stored(Some(variant.as_str())).unwrap();
            assert_eq!(read.known(), Some(*variant));
        }
        for key in ["", "bughouse"] {
            let read = stored(Some(key)).unwrap();
            assert_eq!((read.known(), read.as_str()), (None, key));
        }
        assert_eq!(stored(None), None);
    }
}
