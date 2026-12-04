//! The arguments of broadcasts: their players, downloads and the forms of their organisers, each
//! held to Lichess's own limits so a refusal is said here rather than by Lichess.

use serde::{Deserialize, Serialize};

use super::*;
use crate::types::{
    BroadcastForm, BroadcastInfo, BroadcastRoundForm, BroadcastScope, BroadcastSource,
    BroadcastSourceKind, BroadcastVisibility,
};

/// A page of a creator's broadcasts.
pub type BroadcastPageNumber = Bounded<1, 1000>;

/// A player of a broadcast tournament, as Lichess finds them: their FIDE id, or else their name.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct BroadcastPlayerId(pub String);

impl Validate for BroadcastPlayerId {
    fn validate(value: Value) -> Result<Self, Refusal> {
        const INVALID: &str = "Invalid player.";
        let text: String = decode(value, |_| Some(INVALID))?;
        let text = js::trim(&text);
        min_chars(text, 1, Some(INVALID), "")?;
        max_chars(text, 200, Some(INVALID), "")?;
        Ok(BroadcastPlayerId(text.to_owned()))
    }
}

impl Validate for BroadcastScope {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let scopes: Vec<&str> = BroadcastScope::ALL.iter().map(|s| s.as_str()).collect();
        picked(value, &scopes, Some("Invalid broadcast download."))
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
        ensure(web, Some("Enter a web address."), path, String::new)?;
    }
    Ok(text)
}

impl Validate for BroadcastForm {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let sent: BroadcastForm = decode(value, |keys| match keys {
            ["visibility"] => Some("Invalid visibility."),
            _ => None,
        })?;
        let name = js::trim(&sent.name);
        let length = Some("Broadcast names are 3 to 80 characters.");
        min_chars(name, 3, length, "name")?;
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
        Ok(BroadcastForm {
            name: name.to_owned(),
            info,
            description,
            show_scores: sent.show_scores,
            show_rating_diffs: sent.show_rating_diffs,
            team_table: sent.team_table,
            visibility: sent.visibility,
        })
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
            address(Some(value.to_owned()), "source.value")?.ok_or("Enter the PGN's address.")?;
        }
        BroadcastSourceKind::Urls => {
            let lines: Vec<&str> = value
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            ensure(
                !lines.is_empty(),
                Some("Enter the PGNs' addresses."),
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
                Some("Enter up to 100 Lichess game ids."),
                "",
                String::new,
            )?;
        }
        BroadcastSourceKind::Users => {
            let ok = (1..=MAX_SYNCED).contains(&words)
                && value.split_whitespace().all(|name| username(name).is_ok());
            ensure(
                ok,
                Some("Enter up to 100 Lichess usernames."),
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

impl Validate for BroadcastRoundForm {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let sent: BroadcastRoundForm = decode(value, |keys| match keys {
            ["source", "kind"] => Some("Invalid source."),
            ["startsAt"] => Some("Invalid start."),
            ["delay"] => Some("Invalid delay."),
            _ => None,
        })?;
        let name = js::trim(&sent.name);
        let length = Some("Round names are 3 to 80 characters.");
        min_chars(name, 3, length, "name")?;
        max_chars(name, 80, length, "name")?;
        if let Some(starts) = sent.starts_at {
            // Lichess's earliest start (2013-01-01).
            within(
                starts,
                1_356_998_400_070,
                i64::MAX,
                Some("Invalid start."),
                "startsAt",
            )?;
        }
        if let Some(delay) = sent.delay {
            within(delay, 0, 3600, Some("Invalid delay."), "delay")?;
        }
        Ok(BroadcastRoundForm {
            name: name.to_owned(),
            source: sent.source.map(source).transpose()?,
            starts_at: sent.starts_at,
            delay: sent.delay,
        })
    }
}

impl Validate for BroadcastVisibility {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let all: Vec<&str> = BroadcastVisibility::ALL
            .iter()
            .map(|v| v.as_str())
            .collect();
        picked(value, &all, Some("Invalid visibility."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn checked<T: Validate + Serialize>(value: Value) -> Result<Value, Refusal> {
        check::<T>(value).map(|value| serde_json::to_value(value).unwrap())
    }

    /// A broadcast's form is held to Lichess's limits, and its lines trimmed.
    #[test]
    fn a_broadcast_form_is_held_to_lichess_limits() {
        let form =
            |name: &str, info: Value| json!({ "name": name, "info": info, "visibility": "public" });
        assert_eq!(
            checked::<BroadcastForm>(form(
                " Open ",
                json!({ "location": " Oslo ", "format": "" })
            )),
            Ok(json!({
                "name": "Open",
                "info": { "location": "Oslo" },
                "showScores": false,
                "showRatingDiffs": false,
                "teamTable": false,
                "visibility": "public",
            }))
        );
        assert_eq!(
            checked::<BroadcastForm>(form("ab", json!({}))),
            Err("Broadcast names are 3 to 80 characters.".into())
        );
        assert_eq!(
            checked::<BroadcastForm>(form("Open", json!({ "website": "ftp://x" }))),
            Err("Enter a web address.".into())
        );
        assert!(
            checked::<BroadcastForm>(form("Open", json!({ "fideTimeControl": "bullet" }))).is_err()
        );
        assert_eq!(
            checked::<BroadcastForm>(json!({ "name": "Open", "visibility": "secret" })),
            Err("Invalid visibility.".into())
        );
    }

    /// A round's source names what it reads: an address, game ids or players, at most 100.
    #[test]
    fn a_rounds_source_is_what_its_kind_reads() {
        let round = |kind: &str, value: &str| json!({ "name": "Round 1", "source": { "kind": kind, "value": value } });
        assert_eq!(
            checked::<BroadcastRoundForm>(round("push", "ignored")),
            Ok(json!({ "name": "Round 1", "source": { "kind": "push", "value": "" } }))
        );
        assert!(checked::<BroadcastRoundForm>(round("url", "https://example.org/r1.pgn")).is_ok());
        assert_eq!(
            checked::<BroadcastRoundForm>(round("url", "")),
            Err("Enter the PGN's address.".into())
        );
        assert!(checked::<BroadcastRoundForm>(round("ids", "abcdEFGH ijklMNOP")).is_ok());
        assert_eq!(
            checked::<BroadcastRoundForm>(round("ids", "not-an-id")),
            Err("Enter up to 100 Lichess game ids.".into())
        );
        let many = vec!["alice"; 101].join(" ");
        assert_eq!(
            checked::<BroadcastRoundForm>(round("users", &many)),
            Err("Enter up to 100 Lichess usernames.".into())
        );
        assert_eq!(
            checked::<BroadcastRoundForm>(json!({ "name": "R1" })),
            Err("Round names are 3 to 80 characters.".into())
        );
        assert_eq!(
            checked::<BroadcastRoundForm>(json!({ "name": "Round 1", "delay": 4000 })),
            Err("Invalid delay.".into())
        );
        assert_eq!(
            checked::<BroadcastScope>(json!("season")),
            Err("Invalid broadcast download.".into())
        );
        assert_eq!(
            checked::<BroadcastPlayerId>(json!(" 1503014 ")),
            Ok(json!("1503014"))
        );
        assert_eq!(
            checked::<BroadcastPlayerId>(json!(1503014)),
            Err("Invalid player.".into())
        );
        // Addresses one per line, blank lines skipped; every one is a web address.
        assert!(
            checked::<BroadcastRoundForm>(round(
                "urls",
                "https://example.org/a.pgn\n\n http://example.org/b.pgn "
            ))
            .is_ok()
        );
        assert_eq!(
            checked::<BroadcastRoundForm>(round("urls", "https://example.org/a.pgn\nftp://x")),
            Err("Enter a web address.".into())
        );
        assert_eq!(
            checked::<BroadcastRoundForm>(round("urls", " \n ")),
            Err("Enter the PGNs' addresses.".into())
        );
        assert!(checked::<BroadcastRoundForm>(round("users", "alice bob")).is_ok());
        assert_eq!(
            checked::<BroadcastRoundForm>(round("tv", "alice")),
            Err("Invalid source.".into())
        );
        assert_eq!(
            checked::<BroadcastRoundForm>(json!({ "name": "Round 1", "startsAt": 0 })),
            Err("Invalid start.".into())
        );
        assert_eq!(
            checked::<BroadcastVisibility>(json!("unlisted")),
            Ok(json!("unlisted"))
        );
        assert_eq!(
            checked::<BroadcastVisibility>(json!("secret")),
            Err("Invalid visibility.".into())
        );
    }
}
