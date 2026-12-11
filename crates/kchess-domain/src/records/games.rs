use serde::{Deserialize, Serialize};
use serde_json::Value;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position};

use crate::js;
use crate::named::Named;
use crate::variant::Variant;

use crate::{position, replay, rules};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Wins(Color),
    Draw,
}

impl Outcome {
    pub fn of(over: bool, winner: Option<Color>) -> Option<Outcome> {
        over.then(|| winner.map_or(Outcome::Draw, Outcome::Wins))
    }
}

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

pub fn timeout_winner(pos: &VariantPosition, flagged: Color) -> Option<Color> {
    let winner = !flagged;
    (!pos.has_insufficient_material(winner)).then_some(winner)
}

fn ended(pos: &VariantPosition) -> bool {
    pos.is_variant_end() || pos.is_insufficient_material() || pos.legal_moves().is_empty()
}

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

pub fn setup_draw_reason(variant: Variant, fen: &str, moves: &[&str]) -> Option<&'static str> {
    let replayed = replay::replay_setup(variant, fen, moves)?;
    if !variant.counts_repetition() {
        return None;
    }
    let start = rules::setup_start(variant, fen)?;
    let played: Vec<&str> = replayed.played.iter().map(|m| m.uci.as_str()).collect();
    repetition(start, &played)
}

crate::union!(
    GameStatus {
        Created = "created",
        Started = "started",
        Aborted = "aborted",
        Mate = "mate",
        Resign = "resign",
        Stalemate = "stalemate",
        Timeout = "timeout",
        Draw = "draw",
        OutOfTime = "outoftime",
        Cheat = "cheat",
        NoStart = "noStart",
        UnknownFinish = "unknownFinish",
        InsufficientMaterialClaim = "insufficientMaterialClaim",
        VariantEnd = "variantEnd",
    }
);

impl GameStatus {
    pub const fn in_progress(self) -> bool {
        matches!(self, GameStatus::Created | GameStatus::Started)
    }

    pub const fn aborted(self) -> bool {
        matches!(self, GameStatus::Aborted | GameStatus::NoStart)
    }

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

pub fn is_game_in_progress(status: Option<&Value>) -> bool {
    js::falsy(status)
        || status
            .and_then(Value::as_str)
            .and_then(GameStatus::from_key)
            .is_some_and(GameStatus::in_progress)
}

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
    fn the_fifty_move_rule_draws_only_a_game_that_goes_on() {
        let reason = |fen: &str| setup_draw_reason(Variant::Standard, fen, &[]);
        assert_eq!(
            reason("4k3/8/8/8/8/8/8/R3K3 w - - 100 80"),
            Some("Fifty-move rule")
        );
        assert_eq!(reason("4k3/8/8/8/8/8/8/R3K3 w - - 99 80"), None);
        let bare_kings = "4k3/8/8/8/8/8/8/4K3 w - - 100 80";
        let black_stalemated = "7k/5Q2/6K1/8/8/8/8/8 b - - 100 90";
        let black_mated = "7k/5Q1R/6K1/8/8/8/8/8 b - - 100 90";
        assert_eq!(reason(bare_kings), None);
        assert_eq!(reason(black_stalemated), None);
        assert_eq!(reason(black_mated), None);
    }
}
