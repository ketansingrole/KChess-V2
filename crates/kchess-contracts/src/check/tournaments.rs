//! The arguments of organising Lichess tournaments: teams, a team battle's teams, a Swiss event's
//! settings and how many results to read. (Joining and an arena's settings are in `online`.)

use serde::{Deserialize, Serialize};

use kchess_domain::misc::patterns;
use kchess_domain::variant::{VARIANTS, Variant};

use super::*;
use crate::types::NewSwiss;

/// The clocks a Swiss event may have, in seconds (`clock.limit`).
pub const SWISS_CLOCK_SECONDS: [u32; 31] = [
    0, 15, 30, 45, 60, 90, 120, 180, 240, 300, 360, 420, 480, 600, 900, 1200, 1500, 1800, 2400,
    3000, 3600, 4200, 4800, 5400, 6000, 6600, 7200, 7800, 8400, 9000, 9600,
];

/// The waits between a Swiss event's rounds, in seconds (`roundInterval`): -1 for Lichess's
/// choice, 99999999 for rounds started by hand.
pub(crate) const SWISS_ROUND_INTERVALS: [i64; 20] = [
    -1, 5, 10, 20, 30, 45, 60, 120, 180, 300, 600, 900, 1200, 1800, 2700, 3600, 86400, 172800,
    604800, 99999999,
];

/// How many of an arena's results to read: 1 to 1,000.
pub type ResultCount = Bounded<1, 1000>;

/// How many leaders of each team score in a team battle: 1 to 100.
pub type LeaderCount = Bounded<1, 100>;

/// When a Swiss event's next round starts, in milliseconds since the Unix epoch.
pub type RoundDate = Bounded<1, 9_007_199_254_740_991>;

/// A Lichess team's id: letters, digits, `-` and `_`, at most 60 characters.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct TeamId(pub String);

fn team_id(text: &str) -> Result<(), Refusal> {
    let ok = (1..=60).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ensure(ok, Some("Invalid team."), "", String::new)
}

impl Validate for TeamId {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some("Invalid team."))?;
        team_id(&text)?;
        Ok(TeamId(text))
    }
}

/// The teams of a team battle: 2 to 200 team ids, each once.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamIds(pub Vec<String>);

impl Validate for TeamIds {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let ids: Vec<String> = decode(value, |_| Some("Invalid team."))?;
        let mut seen: Vec<String> = Vec::new();
        for id in ids {
            let id = js::trim(&id).to_owned();
            team_id(&id)?;
            if !seen.iter().any(|kept| kept.eq_ignore_ascii_case(&id)) {
                seen.push(id);
            }
        }
        ensure(
            seen.len() >= 2,
            Some("A team battle needs two teams or more."),
            "",
            String::new,
        )?;
        max_items(&seen, 200, Some("A team battle has at most 200 teams."), "")?;
        Ok(TeamIds(seen))
    }
}

/// The Swiss event as sent, and no other keys.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SentSwiss {
    name: Option<String>,
    clock_limit: u32,
    clock_increment: u32,
    nb_rounds: u32,
    starts_at: Option<f64>,
    round_interval: Option<i64>,
    variant: String,
    rated: bool,
    password: Option<String>,
    description: Option<String>,
}

impl Validate for NewSwiss {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let sent: SentSwiss = decode(value, |keys| match keys {
            ["clockLimit"] => Some("Invalid clock."),
            ["clockIncrement"] => Some("Invalid increment."),
            ["nbRounds"] => Some("Invalid number of rounds."),
            ["roundInterval"] => Some("Invalid wait between rounds."),
            ["variant"] => Some("Invalid variant."),
            _ => None,
        })?;
        let name = match &sent.name {
            Some(name) => {
                let name = js::trim(name);
                let too_long = Some("Swiss names are limited to 30 characters.");
                max_chars(name, 30, too_long, "name")?;
                let punctuation = Some("Use letters, numbers and simple punctuation.");
                matches(name, patterns::arena_name, punctuation, "name", "")?;
                (!name.is_empty()).then(|| name.to_owned())
            }
            None => None,
        };
        let clock = Some("Invalid clock.");
        ensure(
            SWISS_CLOCK_SECONDS.contains(&sent.clock_limit),
            clock,
            "clockLimit",
            String::new,
        )?;
        within(sent.clock_increment, 0, 120, Some("Invalid increment."), "")?;
        ensure(
            sent.clock_limit + sent.clock_increment > 0,
            clock,
            "",
            String::new,
        )?;
        within(
            sent.nb_rounds,
            3,
            100,
            Some("Invalid number of rounds."),
            "",
        )?;
        if let Some(interval) = sent.round_interval {
            let msg = Some("Invalid wait between rounds.");
            ensure(
                SWISS_ROUND_INTERVALS.contains(&interval),
                msg,
                "roundInterval",
                String::new,
            )?;
        }
        if let Some(start) = sent.starts_at {
            let ok = start.is_finite() && start.fract() == 0.0 && start >= 0.0;
            ensure(ok, None, "startsAt", || "a time in milliseconds".into())?;
        }
        one_of(&sent.variant, VARIANTS, Some("Invalid variant."), "variant")?;
        let variant = Variant::from_key(&sent.variant).ok_or("Invalid variant.")?;
        if let Some(password) = &sent.password {
            max_chars(password, 60, None, "password")?;
        }
        if let Some(description) = &sent.description {
            max_chars(description, 2000, None, "description")?;
        }
        Ok(NewSwiss {
            name,
            clock_limit: sent.clock_limit,
            clock_increment: sent.clock_increment,
            nb_rounds: sent.nb_rounds,
            // A whole number of milliseconds, as checked.
            starts_at: sent.starts_at.map(|start| start as i64),
            round_interval: sent.round_interval,
            variant,
            rated: sent.rated,
            password: sent.password.filter(|password| !password.is_empty()),
            description: sent.description.filter(|text| !text.is_empty()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn team_ids_are_slugs_and_a_battle_has_two_or_more() {
        assert_eq!(
            checked::<TeamId>(json!("zhigalko_sergei-fan-club")),
            Ok(json!("zhigalko_sergei-fan-club"))
        );
        assert_eq!(checked::<TeamId>(json!("a/b")), Err("Invalid team.".into()));
        assert_eq!(
            checked::<TeamIds>(json!(["coders", " Coders ", "hhSwTKZv"])),
            Ok(json!(["coders", "hhSwTKZv"]))
        );
        assert_eq!(
            checked::<TeamIds>(json!(["coders"])),
            Err("A team battle needs two teams or more.".into())
        );
    }

    #[test]
    fn a_swiss_takes_lichess_clocks_rounds_and_waits() {
        let swiss = |fields: Value| {
            let mut sent = json!({
                "clockLimit": 300, "clockIncrement": 2, "nbRounds": 7,
                "variant": "standard", "rated": true,
            });
            for (key, value) in fields.as_object().expect("fields") {
                sent[key] = value.clone();
            }
            checked::<NewSwiss>(sent)
        };
        assert!(swiss(json!({})).is_ok());
        assert_eq!(
            swiss(json!({ "clockLimit": 301 })),
            Err("Invalid clock.".into())
        );
        assert_eq!(
            swiss(json!({ "clockLimit": 0, "clockIncrement": 0 })),
            Err("Invalid clock.".into())
        );
        assert_eq!(
            swiss(json!({ "nbRounds": 2 })),
            Err("Invalid number of rounds.".into())
        );
        assert_eq!(
            swiss(json!({ "roundInterval": 7 })),
            Err("Invalid wait between rounds.".into())
        );
        assert_eq!(
            swiss(json!({ "roundInterval": 99999999, "name": "  " })),
            Ok(json!({
                "clockLimit": 300, "clockIncrement": 2, "nbRounds": 7,
                "roundInterval": 99999999, "variant": "standard", "rated": true,
            }))
        );
    }
}
