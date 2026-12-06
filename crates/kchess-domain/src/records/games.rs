//! How a position ended a game, who won
//! on time, PGN result tokens, whether a Lichess game is still being played, and how a game in
//! Game history ended for its player.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position};

use crate::js;
use crate::named::Named;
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
    pub reason: String,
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

    /// The PGN `Result` tag; `*` while the game goes on.
    pub fn tag(outcome: Option<Outcome>) -> &'static str {
        match outcome {
            None => "*",
            Some(Outcome::Wins(Color::White)) => "1-0",
            Some(Outcome::Wins(Color::Black)) => "0-1",
            Some(Outcome::Draw) => "1/2-1/2",
        }
    }

    /// A PGN `Result` tag's outcome; none for `*` or anything else.
    pub fn from_tag(tag: &str) -> Option<Outcome> {
        match tag {
            "1-0" => Some(Outcome::Wins(Color::White)),
            "0-1" => Some(Outcome::Wins(Color::Black)),
            "1/2-1/2" => Some(Outcome::Draw),
            _ => None,
        }
    }
}

/// How the position ended the game, or the draw already found by repetition or the fifty-move
/// rule (`draw`); none while the game goes on.
pub fn board_result(
    pos: &VariantPosition,
    variant: Variant,
    draw: Option<&str>,
) -> Option<GameEnd> {
    let facts = position::info(pos);
    if let Some(outcome) = &facts.outcome {
        let reason = if facts.checkmate {
            "Checkmate"
        } else if facts.stalemate {
            "Stalemate"
        } else if facts.variant_end {
            variant.win_reason().unwrap_or("Game over")
        } else {
            "Insufficient material"
        };
        return Some(GameEnd {
            winner: outcome.winner.and_then(crate::color::from_name),
            reason: reason.to_string(),
        });
    }
    draw.map(|reason| GameEnd {
        winner: None,
        reason: reason.to_string(),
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
fn repetition(mut pos: VariantPosition, moves: &[&str]) -> Option<&'static str> {
    let mut seen = rules::Repetitions::starting_at(&rules::make_fen(&pos));
    for &uci in moves {
        let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
            break;
        };
        pos.play_unchecked(m);
        if seen.reached(&rules::make_fen(&pos)) {
            return Some("Threefold repetition");
        }
    }
    (!ended(&pos) && pos.halfmoves() >= 100).then_some("Fifty-move rule")
}

/// Repetition or the fifty-move rule reached by UCI `moves` from a setup, for the variants where
/// those rules apply.
pub fn setup_draw_reason(variant: Variant, fen: &str, moves: &[&str]) -> Option<&'static str> {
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

    /// How the game ended, in words; none for a status without a name.
    pub const fn label(self) -> Option<&'static str> {
        Some(match self {
            GameStatus::Mate => "Checkmate",
            GameStatus::Resign => "Resignation",
            GameStatus::OutOfTime => "Time out",
            GameStatus::Timeout => "Left the game",
            GameStatus::Draw => "Draw",
            GameStatus::Stalemate => "Stalemate",
            GameStatus::Aborted => "Aborted",
            GameStatus::NoStart => "Did not start",
            GameStatus::Cheat => "Cheat detected",
            GameStatus::VariantEnd => "Variant win",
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
pub fn status_label(status: &Named<GameStatus>) -> &str {
    status
        .known()
        .and_then(GameStatus::label)
        .unwrap_or_else(|| status.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_named_or_shown_as_it_is() {
        let label = |status: &str| status_label(&Named::from(status)).to_string();
        assert_eq!(label("outoftime"), "Time out");
        assert_eq!(label("noStart"), "Did not start");
        assert_eq!(label("unknownFinish"), "unknownFinish");
        assert_eq!(label("someNewEnding"), "someNewEnding");
    }

    /// Every status reads and writes the exact word Lichess sends, and a word KChess does not
    /// know is kept as it came rather than refused.
    #[test]
    fn a_status_keeps_its_lichess_word() {
        let words = [
            "created",
            "started",
            "aborted",
            "mate",
            "resign",
            "stalemate",
            "timeout",
            "draw",
            "outoftime",
            "cheat",
            "noStart",
            "unknownFinish",
            "insufficientMaterialClaim",
            "variantEnd",
        ];
        assert_eq!(GameStatus::ALL.len(), words.len());
        for (status, word) in GameStatus::ALL.iter().zip(words) {
            let json = serde_json::to_value(status).unwrap();
            assert_eq!(json, Value::String(word.into()));
            assert_eq!(
                serde_json::from_value::<GameStatus>(json.clone()).unwrap(),
                *status
            );
            let named: Named<GameStatus> = serde_json::from_value(json.clone()).unwrap();
            assert_eq!(named.known(), Some(*status));
            assert_eq!(serde_json::to_value(&named).unwrap(), json);
        }
        let new: Named<GameStatus> = serde_json::from_str("\"someNewEnding\"").unwrap();
        assert_eq!(new, Named::Other("someNewEnding".into()));
        assert_eq!(serde_json::to_string(&new).unwrap(), "\"someNewEnding\"");
        assert!(is_game_in_progress(Some(&Value::from("started"))));
        assert!(is_game_in_progress(Some(&Value::from(""))));
        assert!(!is_game_in_progress(Some(&Value::from("someNewEnding"))));
    }

    /// The fifty-move rule draws a game that goes on, and none that has ended already.
    #[test]
    fn the_fifty_move_rule_draws_only_a_game_that_goes_on() {
        let reason = |fen: &str| setup_draw_reason(Variant::Standard, fen, &[]);
        assert_eq!(
            reason("4k3/8/8/8/8/8/8/R3K3 w - - 100 80"),
            Some("Fifty-move rule")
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
