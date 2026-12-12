use super::*;

union!(#[doc = "What a broadcast download takes: one round, or every round of the tournament."] BroadcastScope refused crate::said::CHECK_INVALID_BROADCAST_DOWNLOAD { Round = "round", Tour = "tour" });

union!(#[doc = "Who can see a broadcast."] BroadcastVisibility refused crate::said::CHECK_INVALID_VISIBILITY { Public = "public", Unlisted = "unlisted", Private = "private" });

union!(#[doc = "Where a broadcast round's games come from: pushed to it, or read by Lichess from one PGN address, several, Lichess games or Lichess players."] BroadcastSourceKind { Push = "push", Url = "url", Urls = "urls", Ids = "ids", Users = "users" });

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPage {
    pub items: Vec<BroadcastSummary>,
    pub page: u32,
    pub pages: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MyBroadcastRound {
    pub tour_id: String,
    pub tour_name: String,
    pub round_id: String,
    pub round_name: String,
    pub writeable: bool,
    pub ongoing: bool,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPlayer {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fide_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub federation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub played: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPlayerGame {
    pub round_id: String,
    pub game_id: String,
    pub opponent: BroadcastPlayer,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub color: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_diff: Option<i64>,
    pub ongoing: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPlayerDetail {
    pub player: BroadcastPlayer,
    pub games: Vec<BroadcastPlayerGame>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastTeam {
    pub name: String,
    pub match_points: f64,
    pub game_points: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<i64>,
    pub matches: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_control: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fide_time_control: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standings: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regulations: Option<String>,
}

impl BroadcastInfo {
    pub(crate) fn is_empty(&self) -> bool {
        *self == BroadcastInfo::default()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastGroup {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BroadcastForm")]
pub struct BroadcastFormFields {
    pub name: String,
    #[serde(default)]
    pub info: BroadcastInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub show_scores: bool,
    #[serde(default)]
    pub show_rating_diffs: bool,
    #[serde(default)]
    pub team_table: bool,
    pub visibility: BroadcastVisibility,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct BroadcastForm(pub(crate) BroadcastFormFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastSource {
    pub kind: BroadcastSourceKind,
    #[serde(default)]
    pub value: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BroadcastRoundForm")]
pub struct BroadcastRoundFormFields {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<BroadcastSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay: Option<u32>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct BroadcastRoundForm(pub(crate) BroadcastRoundFormFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPushed {
    pub games: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}
