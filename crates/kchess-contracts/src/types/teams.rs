//! Lichess teams: a team, a page of teams, its members and join requests, and its leaders'
//! messages to the members.

use super::*;

/// A Lichess team.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessTeam {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The names of its leaders Lichess shows publicly.
    #[serde(default)]
    pub leaders: Vec<String>,
    #[serde(default)]
    pub nb_members: u64,
    /// Anyone may join without a leader's approval.
    #[serde(default)]
    pub open: bool,
    /// Whether the account asked about is a member: absent when asked without its login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<bool>,
    /// The account asked to join and waits for a leader's approval: absent as `joined` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<bool>,
}

/// One page of teams: a search's results, or the most popular teams.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamList {
    pub teams: Vec<LichessTeam>,
    /// This page, from 1.
    pub page: u32,
    pub pages: u32,
    /// How many teams there are on every page.
    pub total: u64,
}

/// A member of a team.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamMember {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// When they joined, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined_at: Option<i64>,
}

/// A player's request to join a team a leader reviews.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamJoinRequest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// When they asked, in milliseconds since the Unix epoch.
    pub date: i64,
}

/// A message a leader sent every member of a team.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamUpdate {
    pub id: String,
    /// The team it was sent to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<TournamentTeam>,
    pub sender: String,
    pub text: String,
    /// When it was sent, in milliseconds since the Unix epoch.
    pub date: i64,
    pub seen: bool,
}

/// One page of the messages from the account's teams, the newest first.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamUpdatePage {
    pub updates: Vec<TeamUpdate>,
    /// This page, from 1.
    pub page: u32,
    pub pages: u32,
}
