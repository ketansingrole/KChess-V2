//! The arguments of the position lookups and the opening explorer.

use serde::Deserialize;
use serde_json::Value;

use kchess_domain::color::Color;
use kchess_domain::misc::patterns;
use kchess_domain::variant::{VARIANTS, Variant};

use super::*;
use crate::types::{
    LookupMode, LookupOptions, POSITION_LOOKUP_KINDS, PositionLookupKind, SPEEDS, Speed,
};

impl Validate for PositionLookupKind {
    fn validate(value: Value) -> Result<Self, Refusal> {
        picked(value, POSITION_LOOKUP_KINDS, None)
    }
}

/// The explorer filters as sent: their strings checked one by one, for their messages.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentFilters {
    speeds: Option<Vec<String>>,
    ratings: Option<Vec<u64>>,
    player: Option<String>,
    color: Option<SentSide>,
    modes: Option<Vec<LookupMode>>,
    since: Option<String>,
    until: Option<String>,
    database: Option<String>,
    #[serde(rename = "minElo")]
    min_elo: Option<u64>,
    variant: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
enum SentSide {
    White,
    Black,
}

/// The rating groups of the Lichess opening explorer, in order.
pub const EXPLORER_RATINGS: [u32; 9] = [400, 1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500];

impl Validate for LookupOptions {
    fn validate(value: Value) -> Result<Self, Refusal> {
        if matches!(value, Value::Null) {
            return Ok(LookupOptions::default());
        }
        let sent: SentFilters = decode(value, |keys| match keys {
            [] => Some("Invalid explorer filters."),
            _ => None,
        })?;
        let speeds = match sent.speeds {
            Some(speeds) => {
                for speed in &speeds {
                    one_of(speed, SPEEDS, None, "speeds")?;
                }
                max_items(&speeds, 6, None, "speeds")?;
                let read = speeds.into_iter().map(|speed| {
                    serde_json::from_value::<Speed>(Value::String(speed))
                        .map_err(|error| error.to_string())
                });
                Some(read.collect::<Result<_, _>>()?)
            }
            None => None,
        };
        let ratings = match sent.ratings {
            Some(ratings) => {
                let listed: Vec<String> = EXPLORER_RATINGS.iter().map(u32::to_string).collect();
                let mut kept = Vec::with_capacity(ratings.len());
                for rating in ratings {
                    let known = EXPLORER_RATINGS
                        .into_iter()
                        .find(|known| u64::from(*known) == rating);
                    ensure(known.is_some(), None, "ratings", || {
                        format!("one of {}", listed.join(", "))
                    })?;
                    kept.extend(known);
                }
                max_items(&kept, 9, None, "ratings")?;
                Some(kept)
            }
            None => None,
        };
        // Which names a player may have depends on the database: `position_lookup` checks it.
        if let Some(player) = &sent.player {
            ensure(
                (1..=80).contains(&player.trim().chars().count()),
                None,
                "player",
                || "a name".to_string(),
            )?;
        }
        if let Some(database) = &sent.database {
            ensure(is_database_id(database), None, "database", || {
                "a database's id".to_string()
            })?;
        }
        if let Some(elo) = sent.min_elo {
            ensure(elo <= 4000, None, "minElo", || {
                "a rating up to 4000".to_string()
            })?;
        }
        if let Some(modes) = &sent.modes {
            max_items(modes, 2, None, "modes")?;
        }
        for (name, value) in [("since", &sent.since), ("until", &sent.until)] {
            if let Some(value) = value {
                matches(
                    value,
                    patterns::since,
                    None,
                    name,
                    "a year or a year and month",
                )?;
            }
        }
        let variant = match &sent.variant {
            Some(key) => {
                one_of(key, VARIANTS, Some("Invalid variant."), "variant")?;
                Variant::from_key(key)
            }
            None => None,
        };
        Ok(LookupOptions {
            speeds,
            ratings,
            player: sent.player,
            color: sent.color.map(|side| match side {
                SentSide::White => Color::White,
                SentSide::Black => Color::Black,
            }),
            modes: sent.modes,
            since: sent.since,
            until: sent.until,
            database: sent.database,
            min_elo: sent.min_elo.map(|elo| elo as u32),
            variant,
        })
    }
}

/// `positionLookup`'s arguments together: the position is one of the filters' variant, by that
/// variant's rules.
pub(crate) fn position_lookup(
    (kind, fen, options): &(PositionLookupKind, Fen, Option<LookupOptions>),
) -> Result<(), Refusal> {
    let player = options
        .as_ref()
        .and_then(|options| options.player.as_deref());
    match kind {
        PositionLookupKind::Database => {
            let database = options
                .as_ref()
                .and_then(|options| options.database.as_ref());
            ensure(
                database.is_some(),
                Some("Choose a game database."),
                "",
                String::new,
            )?;
        }
        _ => {
            if let Some(player) = player {
                matches(
                    player,
                    patterns::username,
                    None,
                    "player",
                    "a Lichess username",
                )?;
            }
        }
    }
    let variant = options
        .as_ref()
        .and_then(|options| options.variant)
        .filter(|variant| *variant != Variant::Standard);
    analysis_position(&fen.0, variant.map(Variant::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(fields: Vec<(&str, Value)>) -> Value {
        Value::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    #[test]
    fn explorer_filters_keep_their_messages() {
        let speeds = obj(vec![(
            "speeds",
            Value::Array(vec![Value::String("bogus".into())]),
        )]);
        assert!(
            check::<LookupOptions>(speeds)
                .unwrap_err()
                .starts_with("speeds: invalid value, expected one of ultraBullet")
        );
        assert_eq!(
            check::<LookupOptions>(Value::String("x".into())),
            Err("Invalid explorer filters.".into())
        );
        let variant = obj(vec![("variant", Value::String("bughouse".into()))]);
        assert_eq!(
            check::<LookupOptions>(variant),
            Err("Invalid variant.".into())
        );
        let ratings = obj(vec![("ratings", Value::Array(vec![json!(1234.0)]))]);
        assert!(
            check::<LookupOptions>(ratings)
                .unwrap_err()
                .starts_with("ratings: invalid value, expected one of 400, 1000")
        );
    }

    /// A rating written as a float is the integer, one written as text is not a rating, and a
    /// player given as `null` is refused where one left out is none.
    #[test]
    fn a_rating_is_a_number_and_a_player_is_not_null() {
        assert!(check::<LookupOptions>(json!({ "ratings": [1600.0] })).is_ok());
        assert!(check::<LookupOptions>(json!({ "ratings": ["1600"] })).is_err());
        assert!(check::<LookupOptions>(json!({})).is_ok());
        assert!(check::<LookupOptions>(json!({ "player": null })).is_err());
    }
}
