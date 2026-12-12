use super::*;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study_error: Option<crate::said::Said>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct ClearedMisses {
    pub misses: RepertoireMisses,
    pub removed: Keyed<serde_json::Number>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct MistakesAdded {
    pub added: u32,
    pub items: Vec<Drill>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MistakeGame {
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
