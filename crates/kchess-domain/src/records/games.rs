//! How a position ended a game, who won
//! on time, whether a Lichess game is still being played, and how a game in
//! Game history ended for its player.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position};

use crate::js;
use crate::named::Named;
use crate::said::{self, Said};
use crate::variant::Variant;

use crate::{position, replay, rules};

/// How a game ended: the winner, none for a draw, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GameEnd {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::color::option_by_name"
    )]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(
        deserialize_with = "reason_as_read",
        serialize_with = "reason_as_written"
    )]
    #[schemars(with = "String")]
    pub reason: Said,
}

fn reason_as_written<S: serde::Serializer>(reason: &Said, write: S) -> Result<S::Ok, S::Error> {
    write.serialize_str(&reason.english())
}

fn reason_as_read<'de, D: serde::Deserializer<'de>>(read: D) -> Result<Said, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Said(Said),
        Text(String),
    }
    Ok(match Written::deserialize(read)? {
        Written::Said(said) => said,
        Written::Text(text) => recorded(&text),
    })
}

const ENDINGS: [Said; 27] = [
    said::CHECKMATE,
    said::STALEMATE,
    said::INSUFFICIENT_MATERIAL,
    said::THREEFOLD_REPETITION,
    said::FIFTY_MOVE_RULE,
    said::GAME_OVER,
    said::KING_REACHED_THE_CENTRE,
    said::THIRD_CHECK,
    said::LOST_EVERY_PIECE,
    said::KING_EXPLODED,
    said::HORDE_CAPTURED,
    said::KING_REACHED_THE_EIGHTH_RANK,
    said::TIME_OUT,
    said::TIME_OUT_MATE_IMPOSSIBLE,
    said::DRAW_AGREED,
    said::RESIGNATION,
    said::LEFT_THE_GAME,
    said::DRAW_RESULT,
    said::ABORTED,
    said::DID_NOT_START,
    said::CHEAT_DETECTED,
    said::VARIANT_WIN,
    said::YOU_RESIGNED,
    said::TIME_RAN_OUT_MATE_IMPOSSIBLE,
    said::STOCKFISH_RAN_OUT_OF_TIME,
    said::YOU_RAN_OUT_OF_TIME,
    said::IN_PROGRESS,
];

pub fn recorded(text: &str) -> Said {
    let resigned = ["white", "black"].map(said::side_resigned);
    ENDINGS
        .iter()
        .chain(&crate::games::otb_clock::ENDINGS)
        .chain(&crate::games::archive::ENDINGS)
        .chain(&resigned)
        .find(|ending| ending.english() == text)
        .cloned()
        .unwrap_or_else(|| Said::data(text))
}

/// A finished game's result: a side won, or it was drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Wins(Color),
    Draw,
}

impl Outcome {
    /// The result of a game that is `over`, with `winner` (none for a draw).
    pub fn of(over: bool, winner: Option<Color>) -> Option<Outcome> {
        over.then(|| winner.map_or(Outcome::Draw, Outcome::Wins))
    }
}

/// How the position ended the game, or the draw already found by repetition or the fifty-move
/// rule (`draw`); none while the game goes on.
pub fn board_result(
    pos: &VariantPosition,
    variant: Variant,
    draw: Option<&Said>,
) -> Option<GameEnd> {
    let facts = position::info(pos);
    if let Some(outcome) = &facts.outcome {
        let reason = if facts.checkmate {
            said::CHECKMATE
        } else if facts.stalemate {
            said::STALEMATE
        } else if facts.variant_end {
            variant.win_reason().unwrap_or(said::GAME_OVER)
        } else {
            said::INSUFFICIENT_MATERIAL
        };
        return Some(GameEnd {
            winner: outcome.winner.and_then(crate::color::from_name),
            reason,
        });
    }
    draw.map(|reason| GameEnd {
        winner: None,
        reason: reason.clone(),
    })
}

/// Who wins when `flagged` runs out of time: the other side, unless it cannot possibly mate.
pub fn timeout_winner(pos: &VariantPosition, flagged: Color) -> Option<Color> {
    let winner = !flagged;
    (!pos.has_insufficient_material(winner)).then_some(winner)
}

fn ended(pos: &VariantPosition) -> bool {
    pos.is_variant_end() || pos.is_insufficient_material() || pos.legal_moves().is_empty()
}

/// Threefold repetition or the fifty-move rule over `moves` from `pos`, reading each move
/// trimmed when `trim`; the count stops at the first move that is not legal.
fn repetition(mut pos: VariantPosition, moves: &[&str]) -> Option<Said> {
    let mut seen = rules::Repetitions::starting_at(&rules::make_fen(&pos));
    for &uci in moves {
        let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
            break;
        };
        pos.play_unchecked(m);
        if seen.reached(&rules::make_fen(&pos)) {
            return Some(said::THREEFOLD_REPETITION);
        }
    }
    (!ended(&pos) && pos.halfmoves() >= 100).then_some(said::FIFTY_MOVE_RULE)
}

/// Repetition or the fifty-move rule reached by UCI `moves` from a setup, for the variants where
/// those rules apply.
pub fn setup_draw_reason(variant: Variant, fen: &str, moves: &[&str]) -> Option<Said> {
    let replayed = replay::replay_setup(variant, fen, moves)?;
    if !variant.counts_repetition() {
        return None;
    }
    let start = rules::setup_start(variant, fen)?;
    // Replayed moves are read as given, so a padded move ends the count there.
    let played: Vec<&str> = replayed.played.iter().map(|m| m.uci.as_str()).collect();
    repetition(start, &played)
}

crate::union!(
    /// How Lichess says a game stands (its `status`): not yet ended (`created`, `started`), or
    /// how it ended. Lichess may add one, so a field holding it is a `Named<GameStatus>`, which
    /// keeps a status KChess does not know as Lichess sent it.
    GameStatus {
        /// Made, before its first move.
        Created = "created",
        Started = "started",
        Aborted = "aborted",
        Mate = "mate",
        Resign = "resign",
        Stalemate = "stalemate",
        /// A player left the game and the other claimed it.
        Timeout = "timeout",
        Draw = "draw",
        /// A clock ran out.
        OutOfTime = "outoftime",
        Cheat = "cheat",
        /// A player never made a first move.
        NoStart = "noStart",
        UnknownFinish = "unknownFinish",
        InsufficientMaterialClaim = "insufficientMaterialClaim",
        /// The variant's own win (three checks, the king on the hill, ...).
        VariantEnd = "variantEnd",
    }
);

impl GameStatus {
    /// The game goes on: made, or started.
    pub const fn in_progress(self) -> bool {
        matches!(self, GameStatus::Created | GameStatus::Started)
    }

    /// It ended before it was played out: aborted, or a first move never made.
    pub const fn aborted(self) -> bool {
        matches!(self, GameStatus::Aborted | GameStatus::NoStart)
    }

    pub const fn label(self) -> Option<Said> {
        Some(match self {
            GameStatus::Mate => said::CHECKMATE,
            GameStatus::Resign => said::RESIGNATION,
            GameStatus::OutOfTime => said::TIME_OUT,
            GameStatus::Timeout => said::LEFT_THE_GAME,
            GameStatus::Draw => said::DRAW_RESULT,
            GameStatus::Stalemate => said::STALEMATE,
            GameStatus::Aborted => said::ABORTED,
            GameStatus::NoStart => said::DID_NOT_START,
            GameStatus::Cheat => said::CHEAT_DETECTED,
            GameStatus::VariantEnd => said::VARIANT_WIN,
            _ => return None,
        })
    }
}

/// Whether a Lichess game's `status` is live: none, or a game started (`created` is before its
/// first move).
pub fn is_game_in_progress(status: Option<&Value>) -> bool {
    js::falsy(status)
        || status
            .and_then(Value::as_str)
            .and_then(GameStatus::from_key)
            .is_some_and(GameStatus::in_progress)
}

/// How a game ended, in words, from Lichess's status ("mate", "outoftime"); the status itself for
/// one without a name.
pub fn status_label(status: &Named<GameStatus>) -> Said {
    status
        .known()
        .and_then(GameStatus::label)
        .unwrap_or_else(|| Said::data(status.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fifty-move rule draws a game that goes on, and none that has ended already.
    #[test]
    fn the_fifty_move_rule_draws_only_a_game_that_goes_on() {
        let reason = |fen: &str| setup_draw_reason(Variant::Standard, fen, &[]);
        assert_eq!(
            reason("4k3/8/8/8/8/8/8/R3K3 w - - 100 80"),
            Some(said::FIFTY_MOVE_RULE)
        );
        assert_eq!(reason("4k3/8/8/8/8/8/8/R3K3 w - - 99 80"), None);
        // Neither side can mate with a bare king.
        assert_eq!(reason("4k3/8/8/8/8/8/8/4K3 w - - 100 80"), None);
        // Black is stalemated.
        assert_eq!(reason("7k/5Q2/6K1/8/8/8/8/8 b - - 100 90"), None);
        // Black is mated.
        assert_eq!(reason("7k/5Q1R/6K1/8/8/8/8/8 b - - 100 90"), None);
    }
}
