use serde::Serialize;

use super::*;

pub type TeamListPage = Bounded<1, 1000>;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamQuery(String);

impl TryFrom<Value> for TeamQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_SEARCH))?;
        let text = js::trim(&text);
        max_chars(
            text,
            100,
            Some(crate::said::CHECK_SEARCHES_ARE_LIMITED_TO_100_CHARACTERS),
            "",
        )?;
        Ok(TeamQuery(text.to_owned()))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamJoinMessage(String);

impl TryFrom<Value> for TeamJoinMessage {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_MESSAGE))?;
        let text = js::trim(&text);
        min_chars(
            text,
            30,
            Some(crate::said::CHECK_TELL_THE_LEADERS_A_LITTLE_MORE_AT_LEAST),
            "",
        )?;
        max_chars(
            text,
            2000,
            Some(crate::said::CHECK_REQUESTS_ARE_LIMITED_TO_2_000_CHARACTERS),
            "",
        )?;
        Ok(TeamJoinMessage(text.to_owned()))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamPassword(String);

impl TryFrom<Value> for TeamPassword {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_PASSWORD))?;
        max_chars(&text, 100, Some(crate::said::CHECK_INVALID_PASSWORD), "")?;
        Ok(TeamPassword(text))
    }
}

parsed!(TeamQuery, TeamJoinMessage, TeamPassword);

text!(TeamQuery, TeamJoinMessage, TeamPassword);
