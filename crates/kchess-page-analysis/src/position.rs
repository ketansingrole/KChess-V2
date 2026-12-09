//! The position shown: its rules, whether the game is over, the threat, and the position and
//! context the engine is given.

use super::AnalysisPage;
use crate::game::tree::{analysis_context, moves_of};
use gpui_kit::*;
use kchess_domain::result::GameResult;
use kchess_domain::variant::{Setup, Variant};
use shakmaty::variant::VariantPosition;
use shakmaty::{Position as _, Square};

pub(super) fn now_square(uci: &str, range: std::ops::Range<usize>) -> Option<Square> {
    uci.get(range)?.parse().ok()
}

/// A position of the tree, read by its variant's rules.
pub(super) fn position_of(variant: Variant, fen: &str) -> Option<VariantPosition> {
    kchess_domain::rules::setup_start(variant, fen)
}

/// The position with the other side to move (a null move), whose best line is the threat; `None`
/// in check, where the side to move cannot pass.
fn threat_fen(variant: Variant, fen: &str) -> Option<String> {
    let position = position_of(variant, fen)?;
    if position.is_check() {
        return None;
    }
    let passed = position.swap_turn().ok()?;
    Some(kchess_domain::rules::make_fen(&passed))
}

/// Checkmate, stalemate, bare kings or a variant's own ending (an exploded king, a king on the
/// hill…) end the analysis: there is nothing to search.
pub(super) fn game_over(position: Option<&VariantPosition>) -> Option<&'static str> {
    let position = position?;
    let info = kchess_domain::position::info(position);
    if info.variant_end {
        Some(match position {
            VariantPosition::Atomic(_) => "King exploded",
            VariantPosition::KingOfTheHill(_) => "King reached the centre",
            VariantPosition::ThreeCheck(_) => "Third check",
            VariantPosition::RacingKings(_) => "King reached the last rank",
            VariantPosition::Antichess(_) => "No pieces left",
            VariantPosition::Horde(_) => "The horde is captured",
            _ => "Game over",
        })
    } else if info.checkmate {
        Some("Checkmate")
    } else if info.stalemate {
        Some("Stalemate")
    } else if info.insufficient {
        Some("Insufficient material")
    } else {
        None
    }
}

/// The result of a position that ends the game: a win, or a draw.
pub(super) fn result_of(position: &VariantPosition) -> GameResult {
    let info = kchess_domain::position::info(position);
    let winner = info.outcome.and_then(|outcome| outcome.winner);
    GameResult::won_by(winner.and_then(kchess_domain::color::from_name))
}

impl AnalysisPage {
    pub(super) fn position(&self) -> Option<VariantPosition> {
        position_of(self.root.variant(), &self.node().fen)
    }

    /// Whether the game on the board is played by standard rules (standard chess or Chess960):
    /// cloud evaluation and the editor are theirs.
    pub(super) fn standard_rules(&self) -> bool {
        self.root.variant().standard_rules()
    }

    /// The position shown, as a game to play from: in the game's variant, or (standard chess)
    /// castling as Chess960 when its rooks need it.
    pub(super) fn play_setup(&self) -> Setup {
        let fen = self.node().fen.clone();
        match self.fairy_variant() {
            Some(variant) => Setup { variant, fen },
            None => crate::game::setup_from_fen(&fen),
        }
    }

    /// The game's variant when Fairy-Stockfish analyses and reviews it.
    pub(crate) fn fairy_variant(&self) -> Option<Variant> {
        (!self.standard_rules()).then(|| self.root.variant())
    }

    pub(super) fn context(&self) -> String {
        analysis_context(&self.root.fen, &moves_of(&self.path))
    }

    /// The position the threat is searched from, while the threat is shown and the side to move
    /// could pass.
    pub(super) fn threat_position(&self) -> Option<String> {
        self.threat
            .then(|| threat_fen(self.root.variant(), &self.node().fen))
            .flatten()
    }

    /// The position the engine searches: the one shown, or its threat's.
    pub(super) fn engine_fen(&self) -> String {
        self.threat_position()
            .unwrap_or_else(|| self.node().fen.clone())
    }

    /// The engine's search and its cache entry: the threat's position stands on its own.
    pub(super) fn engine_context(&self) -> String {
        match self.threat_position() {
            Some(fen) => analysis_context::<&str>(&fen, &[]),
            None => self.context(),
        }
    }

    /// Show or hide the opponent's threat (X, as on Lichess).
    pub(crate) fn toggle_threat(&mut self, cx: &mut Context<Self>) {
        if self.hides_engine() {
            return;
        }
        self.threat = !self.threat;
        self.engine_changed(cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn threat_shown(&self) -> Option<String> {
        self.threat_position()
    }
}

#[cfg(test)]
mod position_tests {
    use super::{GameResult, Variant, game_over, now_square, position_of, result_of, threat_fen};
    use crate::Tool;
    use shakmaty::Square;

    /// Why `fen` in `variant` ends the analysis, and its result.
    fn ended(variant: Variant, fen: &str) -> (Option<&'static str>, Option<GameResult>) {
        let position = position_of(variant, fen);
        assert!(position.is_some(), "{variant:?} reads {fen}");
        let over = game_over(position.as_ref());
        (over, over.and(position.as_ref().map(result_of)))
    }

}
