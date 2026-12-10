//! The arguments of the notification centre's methods.

use serde::Serialize;

use super::*;
use crate::types::{NotificationInput, NotificationInputFields, NotificationLink};

const NOTIFICATION: crate::said::Said = crate::said::CHECK_INVALID_NOTIFICATION;

/// A kept notification's id: 1 to 64 letters, digits and `-`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct NotificationId(String);

impl TryFrom<Value> for NotificationId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let id: String = decode(value, |_| Some(NOTIFICATION))?;
        ensure(identifier(&id), Some(NOTIFICATION), "", String::new)?;
        Ok(NotificationId(id))
    }
}

/// 1 to 64 letters, digits, `-`, `_`, `.`, `:` and `/`: the ids Lichess and KChess give.
fn identifier(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/'))
}

/// An id inside a link: empty only where `empty` allows it.
fn link_id(text: &str, empty: bool) -> Result<(), Refusal> {
    ensure(
        (empty && text.is_empty()) || identifier(text),
        Some(NOTIFICATION),
        "",
        String::new,
    )
}

impl TryFrom<Value> for NotificationInput {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let input: NotificationInputFields = decode(value, |_| Some(NOTIFICATION))?;
        min_chars(input.title.trim(), 1, Some(NOTIFICATION), "title")?;
        max_chars(&input.title, 200, None, "title")?;
        max_chars(&input.body, 500, None, "body")?;
        if let Some(key) = &input.key {
            link_id(key, false)?;
        }
        match &input.link {
            NotificationLink::None
            | NotificationLink::LiveGame
            | NotificationLink::ComputerGame => {}
            NotificationLink::Challenge { id } => link_id(id, false)?,
            NotificationLink::Correspondence { account, game } => {
                link_id(account, false)?;
                link_id(game, false)?;
            }
            NotificationLink::BroadcastRound { round, game } => {
                link_id(round, false)?;
                link_id(game, true)?;
            }
            NotificationLink::Update { version } => link_id(version, false)?,
            NotificationLink::Watch { game } => link_id(game, false)?,
        }
        Ok(NotificationInput(input))
    }
}

parsed!(NotificationId, NotificationInput);

text!(NotificationId);

value!(NotificationInput: NotificationInputFields);
