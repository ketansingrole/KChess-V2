//! Engine strength levels: the ladder from weakest to
//! strongest, and how a chosen set of levels is kept and substituted.

use serde::{Deserialize, Serialize};

use super::data::data;
use crate::js;
use crate::misc::constants::EngineLevel;

/// One rung of the ladder (`EngineLevelInfo`), from `data/training.json`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EngineLevelInfo {
    pub id: EngineLevel,
    pub label: String,
    pub elo: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uci_elo: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random_move: Option<f64>,
    pub time: f64,
}

/// The ladder from the weakest level to the strongest.
pub fn ladder() -> &'static [EngineLevelInfo] {
    &data().engine_ladder
}

/// The levels a new profile enables.
pub fn default_levels() -> &'static [EngineLevel] {
    &data().default_engine_levels
}

/// The ladder entry for a level; a test holds the built-in ladder to every level.
pub fn info(level: EngineLevel) -> &'static EngineLevelInfo {
    ladder()
        .iter()
        .find(|entry| entry.id == level)
        .unwrap_or_else(|| panic!("the built-in engine ladder has no {}", level.as_str()))
}

/// "Grandmaster · ~2550", "Stockfish Max · Full strength".
pub fn label(level: EngineLevel) -> String {
    let entry = info(level);
    let strength = match entry.elo {
        Some(elo) => format!("~{}", js::number_to_string(elo)),
        None => "Full strength".into(),
    };
    format!("{} · {strength}", entry.label)
}

/// The levels of `levels`, in ladder order; the default levels when there are none.
pub fn normalize(levels: &[EngineLevel]) -> Vec<EngineLevel> {
    let kept: Vec<EngineLevel> = ladder()
        .iter()
        .filter(|entry| levels.contains(&entry.id))
        .map(|entry| entry.id)
        .collect();
    if kept.is_empty() {
        default_levels().to_vec()
    } else {
        kept
    }
}

/// The level of `levels` whose rating is nearest `rating`, the weaker on a tie; full strength
/// (no rating) only when nothing else is offered.
pub fn nearest(levels: &[EngineLevel], rating: u32) -> Option<EngineLevel> {
    let rated = levels
        .iter()
        .filter_map(|level| Some((*level, info(*level).elo?)));
    rated
        .min_by(|(_, a), (_, b)| {
            let (a, b) = ((a - f64::from(rating)).abs(), (b - f64::from(rating)).abs());
            a.total_cmp(&b)
        })
        .map(|(level, _)| level)
        .or_else(|| levels.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_has_every_level_once_weakest_first() {
        let ids: Vec<EngineLevel> = ladder().iter().map(|entry| entry.id).collect();
        assert_eq!(ids, EngineLevel::ALL);
        for level in EngineLevel::ALL {
            assert_eq!(info(*level).id, *level);
        }
    }
}
