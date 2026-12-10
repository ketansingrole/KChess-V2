//! The arguments of Lichess teams: a search, a page of a list, and what joining sends. (A team's
//! id is `TeamId`, in `tournaments`.)

use serde::Serialize;

use super::*;

/// A page of a list of teams or of team messages, from 1.
pub type TeamListPage = Bounded<1, 1000>;

/// Text to search teams for, trimmed: at most 100 characters, empty for the most popular teams.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamQuery(String);

impl TryFrom<Value> for TeamQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some("Invalid search."))?;
        let text = js::trim(&text);
        max_chars(
            text,
            100,
            Some("Searches are limited to 100 characters."),
            "",
        )?;
        Ok(TeamQuery(text.to_owned()))
    }
}

/// What a player tells the leaders of a team that reviews who joins, trimmed: 30 to 2,000
/// characters, as Lichess asks.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamJoinMessage(String);

impl TryFrom<Value> for TeamJoinMessage {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some("Invalid message."))?;
        let text = js::trim(&text);
        min_chars(
            text,
            30,
            Some("Tell the leaders a little more: at least 30 characters."),
            "",
        )?;
        max_chars(
            text,
            2000,
            Some("Requests are limited to 2,000 characters."),
            "",
        )?;
        Ok(TeamJoinMessage(text.to_owned()))
    }
}

/// A team's entry password: at most 100 characters.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamPassword(String);

impl TryFrom<Value> for TeamPassword {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some("Invalid password."))?;
        max_chars(&text, 100, Some("Invalid password."), "")?;
        Ok(TeamPassword(text))
    }
}

parsed!(TeamQuery, TeamJoinMessage, TeamPassword);

text!(TeamQuery, TeamJoinMessage, TeamPassword);
