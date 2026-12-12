//! Broadcast tournaments beyond watching them: their players and team standings, who made them,
//! downloading their games, and running your own.

use super::*;

union!(#[doc = "What a broadcast download takes: one round, or every round of the tournament."] BroadcastScope refused crate::said::CHECK_INVALID_BROADCAST_DOWNLOAD { Round = "round", Tour = "tour" });

union!(#[doc = "Who can see a broadcast."] BroadcastVisibility refused crate::said::CHECK_INVALID_VISIBILITY { Public = "public", Unlisted = "unlisted", Private = "private" });

union!(#[doc = "Where a broadcast round's games come from: pushed to it, or read by Lichess from one PGN address, several, Lichess games or Lichess players."] BroadcastSourceKind { Push = "push", Url = "url", Urls = "urls", Ids = "ids", Users = "users" });

/// A page of broadcasts: a creator's, newest first.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPage {
    pub items: Vec<BroadcastSummary>,
    pub page: u32,
    pub pages: u32,
}

/// A broadcast round the account is a member of, with its tournament.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MyBroadcastRound {
    pub tour_id: String,
    pub tour_name: String,
    pub round_id: String,
    pub round_name: String,
    /// The account may change it (push games, edit, reset); otherwise it was only invited.
    pub writeable: bool,
    pub ongoing: bool,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
}

/// A player of a broadcast tournament.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPlayer {
    /// How Lichess finds the player in the tournament: their FIDE id, or else their name.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fide_id: Option<u64>,
    /// The federation's three letters.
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

/// One game of a broadcast player, from their side.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPlayerGame {
    pub round_id: String,
    /// The board's id in its round.
    pub game_id: String,
    pub opponent: BroadcastPlayer,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub color: Color,
    /// What the player scored: `1`, `1/2` or `0`; none while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_diff: Option<i64>,
    pub ongoing: bool,
}

/// A broadcast player with their games in the tournament.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPlayerDetail {
    pub player: BroadcastPlayer,
    pub games: Vec<BroadcastPlayerGame>,
}

/// A team in a broadcast's team standings.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastTeam {
    pub name: String,
    pub match_points: f64,
    pub game_points: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<i64>,
    /// The matches it has played.
    pub matches: u32,
}

/// What a broadcast tournament says of itself beside its name: Lichess keeps each line as given.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The time control, in words ("Classical").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_control: Option<String>,
    /// FIDE's rating category of the time control: `standard`, `rapid` or `blitz`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fide_time_control: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Up to four of its best players.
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
    /// Nothing said: left out of an answer, as Lichess leaves it out.
    pub(crate) fn is_empty(&self) -> bool {
        *self == BroadcastInfo::default()
    }
}

/// The broadcasts a tournament is grouped with (an Olympiad's open and women's sections).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastGroup {
    pub id: String,
    pub name: String,
}

/// A broadcast tournament to create, or the whole of one to change: Lichess empties whatever an
/// edit leaves out.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BroadcastForm")]
pub struct BroadcastFormFields {
    pub name: String,
    #[serde(default)]
    pub info: BroadcastInfo,
    /// The long description, in Markdown.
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

/// Where a round's games come from, and the address, game ids or players it reads.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastSource {
    pub kind: BroadcastSourceKind,
    /// Empty for pushed games.
    #[serde(default)]
    pub value: String,
}

/// A broadcast round to add, or what to change of one: an edit changes only what it names.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BroadcastRoundForm")]
pub struct BroadcastRoundFormFields {
    pub name: String,
    /// None: pushed games for a new round, the source unchanged for an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<BroadcastSource>,
    /// When it starts, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
    /// How long moves wait before they show, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay: Option<u32>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct BroadcastRoundForm(pub(crate) BroadcastRoundFormFields);

/// What Lichess made of pushed PGN: how many games it took, and why it refused any.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastPushed {
    pub games: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}
