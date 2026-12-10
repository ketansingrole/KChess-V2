//! The library as one read, and the mistakes drilled from games.

use super::*;

/// The local library as saved. Its entries are the stored documents, read with the domain's
/// codecs: studies, played games, mistake drills, sessions by kind, tournaments joined from
/// KChess, the repertoires' missed positions and their review schedule.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub studies: Vec<Study>,
    pub games: Vec<PlayedGame>,
    pub mistakes: Vec<Drill>,
    pub sessions: Sessions,
    pub joined_tournaments: Vec<JoinedTournament>,
    pub repertoire_misses: RepertoireMisses,
    pub repertoire_schedule: RepertoireSchedule,
    /// Why the studies could not be read (they are kept, and shown as none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study_error: Option<crate::said::Said>,
}

/// A repertoire's misses cleared: every repertoire's misses left, and the cleared one's counts as
/// they were stored, for Undo. The window that cleared knew only its own copy, so Undo once put
/// back that copy and lost a miss another window had recorded meanwhile.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct ClearedMisses {
    pub misses: RepertoireMisses,
    pub removed: Keyed<serde_json::Number>,
}

/// The drills after adding a review's mistakes; `added` counts the new ones.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct MistakesAdded {
    pub added: u32,
    pub items: Vec<Drill>,
}

/// A reviewed game with positions in practice, and its game when known: a synced Lichess game
/// (`gameId`, `account`), or one played here (the side named "You" is `player`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MistakeGame {
    /// The review's key.
    pub key: String,
    pub fen: String,
    pub moves: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub player: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub played_at: f64,
}
