//! The arguments of Lichess teams: a search, a page of a list, and what joining sends. (A team's
//! id is `TeamId`, in `tournaments`.)

use serde::{Deserialize, Serialize};

use super::*;

/// A page of a list of teams or of team messages, from 1.
pub type TeamListPage = Bounded<1, 1000>;

/// Text to search teams for, trimmed: at most 100 characters, empty for the most popular teams.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct TeamQuery(pub String);

impl Validate for TeamQuery {
    fn validate(value: Value) -> Result<Self, Refusal> {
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
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct TeamJoinMessage(pub String);

impl Validate for TeamJoinMessage {
    fn validate(value: Value) -> Result<Self, Refusal> {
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
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct TeamPassword(pub String);

impl Validate for TeamPassword {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some("Invalid password."))?;
        max_chars(&text, 100, Some("Invalid password."), "")?;
        Ok(TeamPassword(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_team_search_is_trimmed_and_may_be_empty() {
        assert_eq!(
            checked::<TeamQuery>(json!("  coders ")),
            Ok(json!("coders"))
        );
        assert_eq!(checked::<TeamQuery>(json!("")), Ok(json!("")));
        assert_eq!(
            checked::<TeamQuery>(json!("x".repeat(101))),
            Err("Searches are limited to 100 characters.".into())
        );
        assert_eq!(
            checked::<TeamQuery>(json!(3)),
            Err("Invalid search.".into())
        );
    }

    #[test]
    fn a_join_request_says_enough_and_not_too_much() {
        let enough = "I play every Thursday and would like to join.";
        assert_eq!(
            checked::<TeamJoinMessage>(json!(format!("  {enough}  "))),
            Ok(json!(enough))
        );
        assert_eq!(
            checked::<TeamJoinMessage>(json!("Let me in")),
            Err("Tell the leaders a little more: at least 30 characters.".into())
        );
        assert_eq!(
            checked::<TeamJoinMessage>(json!("x".repeat(2001))),
            Err("Requests are limited to 2,000 characters.".into())
        );
        assert_eq!(
            checked::<TeamPassword>(json!("x".repeat(101))),
            Err("Invalid password.".into())
        );
        assert_eq!(checked::<TeamPassword>(json!("open")), Ok(json!("open")));
    }
}
