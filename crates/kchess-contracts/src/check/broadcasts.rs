//! The arguments of broadcasts: their players, downloads and the forms of their organisers, each
//! held to Lichess's own limits so a refusal is said here rather than by Lichess.

use serde::Serialize;

use super::*;
use crate::types::{
    BroadcastForm, BroadcastFormFields, BroadcastInfo, BroadcastRoundForm,
    BroadcastRoundFormFields, BroadcastSource, BroadcastSourceKind,
};

/// A page of a creator's broadcasts.
pub type BroadcastPageNumber = Bounded<1, 1000>;

/// A player of a broadcast tournament, as Lichess finds them: their FIDE id, or else their name.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct BroadcastPlayerId(String);

impl TryFrom<Value> for BroadcastPlayerId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_PLAYER;
        let text: String = decode(value, |_| Some(INVALID))?;
        let text = js::trim(&text);
        min_chars(text, 1, Some(INVALID), "")?;
        max_chars(text, 200, Some(INVALID), "")?;
        Ok(BroadcastPlayerId(text.to_owned()))
    }
}

/// A line of text, trimmed; empty is none.
fn line(text: Option<String>, max: usize, path: &str) -> Result<Option<String>, Refusal> {
    let Some(text) = text else {
        return Ok(None);
    };
    let text = js::trim(&text);
    max_chars(text, max, None, path)?;
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// An address Lichess may open: http or https, trimmed; empty is none.
fn address(text: Option<String>, path: &str) -> Result<Option<String>, Refusal> {
    let text = line(text, 600, path)?;
    if let Some(text) = &text {
        let web = text.starts_with("https://") || text.starts_with("http://");
        ensure(
            web,
            Some(crate::said::CHECK_ENTER_A_WEB_ADDRESS),
            path,
            String::new,
        )?;
    }
    Ok(text)
}

impl TryFrom<Value> for BroadcastForm {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: BroadcastFormFields = decode(value, |keys| match keys {
            ["visibility"] => Some(crate::said::CHECK_INVALID_VISIBILITY),
            _ => None,
        })?;
        let name = js::trim(&sent.name);
        let length = Some(crate::said::CHECK_BROADCAST_NAMES_ARE_3_TO_80_CHARACTERS);
        min_chars(name, 3, length.clone(), "name")?;
        max_chars(name, 80, length, "name")?;
        let info = sent.info;
        let fide_time_control = match info.fide_time_control {
            Some(tc) => {
                one_of(
                    &tc,
                    &["standard", "rapid", "blitz"],
                    None,
                    "info.fideTimeControl",
                )?;
                Some(tc)
            }
            None => None,
        };
        let info = BroadcastInfo {
            format: line(info.format, 80, "info.format")?,
            time_control: line(info.time_control, 80, "info.timeControl")?,
            fide_time_control,
            time_zone: line(info.time_zone, 80, "info.timeZone")?,
            location: line(info.location, 80, "info.location")?,
            players: line(info.players, 120, "info.players")?,
            website: address(info.website, "info.website")?,
            standings: address(info.standings, "info.standings")?,
            regulations: address(info.regulations, "info.regulations")?,
        };
        let description = match sent.description {
            Some(text) => {
                max_chars(&text, 20_000, None, "description")?;
                (!text.trim().is_empty()).then_some(text)
            }
            None => None,
        };
        Ok(BroadcastForm(BroadcastFormFields {
            name: name.to_owned(),
            info,
            description,
            show_scores: sent.show_scores,
            show_rating_diffs: sent.show_rating_diffs,
            team_table: sent.team_table,
            visibility: sent.visibility,
        }))
    }
}

/// The most game ids or players a round reads.
const MAX_SYNCED: usize = 100;

/// A round's source: an address, addresses one per line, or up to 100 game ids or players.
fn source(source: BroadcastSource) -> Result<BroadcastSource, Refusal> {
    let value = js::trim(&source.value);
    let words = value.split_whitespace().count();
    match source.kind {
        BroadcastSourceKind::Push => {
            return Ok(BroadcastSource {
                kind: source.kind,
                value: String::new(),
            });
        }
        BroadcastSourceKind::Url => {
            address(Some(value.to_owned()), "source.value")?
                .ok_or(crate::said::CHECK_ENTER_THE_PGNS_ADDRESS)?;
        }
        BroadcastSourceKind::Urls => {
            let lines: Vec<&str> = value
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            ensure(
                !lines.is_empty(),
                Some(crate::said::CHECK_ENTER_THE_PGNS_ADDRESSES),
                "",
                String::new,
            )?;
            for line in lines {
                address(Some(line.to_owned()), "source.value")?;
            }
        }
        BroadcastSourceKind::Ids => {
            let ok = (1..=MAX_SYNCED).contains(&words)
                && value.split_whitespace().all(patterns::game_id);
            ensure(
                ok,
                Some(crate::said::CHECK_ENTER_UP_TO_100_LICHESS_GAME_IDS),
                "",
                String::new,
            )?;
        }
        BroadcastSourceKind::Users => {
            let ok = (1..=MAX_SYNCED).contains(&words)
                && value.split_whitespace().all(|name| username(name).is_ok());
            ensure(
                ok,
                Some(crate::said::CHECK_ENTER_UP_TO_100_LICHESS_USERNAMES),
                "",
                String::new,
            )?;
        }
    }
    max_chars(value, 20_000, None, "source.value")?;
    Ok(BroadcastSource {
        kind: source.kind,
        value: value.to_owned(),
    })
}

impl TryFrom<Value> for BroadcastRoundForm {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: BroadcastRoundFormFields = decode(value, |keys| match keys {
            ["source", "kind"] => Some(crate::said::CHECK_INVALID_SOURCE),
            ["startsAt"] => Some(crate::said::CHECK_INVALID_START),
            ["delay"] => Some(crate::said::CHECK_INVALID_DELAY),
            _ => None,
        })?;
        let name = js::trim(&sent.name);
        let length = Some(crate::said::CHECK_ROUND_NAMES_ARE_3_TO_80_CHARACTERS);
        min_chars(name, 3, length.clone(), "name")?;
        max_chars(name, 80, length, "name")?;
        if let Some(starts) = sent.starts_at {
            // Lichess's earliest start (2013-01-01).
            within(
                starts,
                1_356_998_400_070,
                i64::MAX,
                Some(crate::said::CHECK_INVALID_START),
                "startsAt",
            )?;
        }
        if let Some(delay) = sent.delay {
            within(
                delay,
                0,
                3600,
                Some(crate::said::CHECK_INVALID_DELAY),
                "delay",
            )?;
        }
        Ok(BroadcastRoundForm(BroadcastRoundFormFields {
            name: name.to_owned(),
            source: sent.source.map(source).transpose()?,
            starts_at: sent.starts_at,
            delay: sent.delay,
        }))
    }
}

parsed!(BroadcastPlayerId, BroadcastForm, BroadcastRoundForm);

text!(BroadcastPlayerId);

value!(
    BroadcastForm: BroadcastFormFields,
    BroadcastRoundForm: BroadcastRoundFormFields
);
