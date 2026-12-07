//! The reader of a challenge event from an account's event stream, a pure rule (the stream's
//! other events are read by `kchess-readers`).
//!
//! Unknown keys pass, an optional key may be absent but not null, lengths count UTF-16 units,
//! and a malformed event is not a challenge at all. The variant mapping comes from
//! `crate::online_game`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use crate::named::Named;
use crate::perf::Speed;
use crate::variant::Variant;

crate::wire_enum!(#[doc = "Which color the challenger requests."] ChallengeColor, CHALLENGE_COLORS {
    Random = "random",
    White = "white",
    Black = "black",
});

/// What to play online and how: a public seek, or a challenge to `target`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnlineOptions {
    /// Minutes on the clock; ignored for correspondence games (`days`).
    pub minutes: u32,
    /// Seconds added per move.
    pub increment: u32,
    /// Correspondence: days per move instead of a clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
    /// Standard when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<crate::variant::Variant>,
    /// A direct challenge from this position (standard or Chess960 rules).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    pub color: ChallengeColor,
    /// Rated games change the Lichess rating; casual ones do not.
    pub rated: bool,
    /// The player challenged; a public seek without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Which connected account plays; the first connected one without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Play Lichess's computer at this level (1 to 8) instead of a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_level: Option<u8>,
}

/// A Lichess game id: `^[a-zA-Z0-9]{8,12}$`.
fn is_game_id(text: &str) -> bool {
    (8..=12).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// A player as a challenge names them (`PlayerRef`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provisional: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TimeControl {
    Clock { limit: Number, increment: Number },
    Correspondence { days: Number },
    Unlimited,
}

crate::union!(
    /// Whether a challenge was received or sent.
    ChallengeDirection {
        In = "in",
        Out = "out",
    }
);

/// A pending challenge to or from one of the connected accounts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChallengeInfo {
    pub id: String,
    /// The connected account it was sent to (incoming) or from (outgoing).
    pub account: String,
    pub direction: ChallengeDirection,
    pub opponent: PlayerRef,
    /// Lichess's variant key (`fromPosition` for standard chess from another start).
    pub variant: Named<Variant>,
    pub variant_name: String,
    pub rated: bool,
    pub speed: Named<Speed>,
    pub time_control: TimeControl,
    pub color: ChallengeColor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rematch_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_fen: Option<String>,
    pub playable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub received_at: i64,
}

/// A challenge event: its type (`challenge`, `challengeCanceled` or `challengeDeclined`) and the
/// challenge it names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChallengeEvent {
    pub kind: String,
    pub info: ChallengeInfo,
}

type Object = Map<String, Value>;

/// A text's length in UTF-16 code units, as Lichess's limits count it.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// One optional key: `Some(None)` when absent, `Some(Some(_))` when it passes,
/// `None` when it is present and fails (null fails too).
fn optional<'a, T>(
    object: &'a Object,
    key: &str,
    check: impl Fn(&'a Value) -> Option<T>,
) -> Option<Option<T>> {
    match object.get(key) {
        None => Some(None),
        Some(value) => check(value).map(Some),
    }
}

/// A string within `max` UTF-16 units.
fn text(value: &Value, max: usize) -> Option<&str> {
    value.as_str().filter(|text| units(text) <= max)
}

/// A number, at least 0.
fn non_negative(value: &Value) -> Option<Number> {
    let number = value.as_number()?;
    number.as_f64().filter(|n| *n >= 0.0)?;
    Some(number.clone())
}

fn picklist<'a>(value: &'a Value, options: &[&str]) -> Option<&'a str> {
    value.as_str().filter(|text| options.contains(text))
}

fn game_id(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| is_game_id(text))
}

struct User {
    id: String,
    name: String,
    rating: Option<Number>,
    title: Option<String>,
    provisional: Option<bool>,
    online: Option<bool>,
}

fn user(value: &Value) -> Option<User> {
    let object = value.as_object()?;
    let id = text(object.get("id")?, 40)?.to_string();
    let name = text(object.get("name")?, 40)?.to_string();
    let rating = optional(object, "rating", non_negative_any)?;
    // A null title is read as no title.
    let title = optional(object, "title", |v| {
        if v.is_null() {
            Some(None)
        } else {
            text(v, 8).map(|t| Some(t.to_string()))
        }
    })?
    .flatten();
    let provisional = optional(object, "provisional", Value::as_bool)?;
    let online = optional(object, "online", Value::as_bool)?;
    Some(User {
        id,
        name,
        rating,
        title,
        provisional,
        online,
    })
}

/// A finite number of any sign.
fn non_negative_any(value: &Value) -> Option<Number> {
    value.as_number().cloned()
}

/// `nullable(user)` under a required key.
fn nullable_user(object: &Object, key: &str) -> Option<Option<User>> {
    let value = object.get(key)?;
    if value.is_null() {
        Some(None)
    } else {
        user(value).map(Some)
    }
}

/// The parts of the challenge schema the reader keeps; the rest is validated and dropped.
struct Challenge {
    id: String,
    challenger: Option<User>,
    dest_user: Option<User>,
    variant_key: String,
    variant_name: Option<String>,
    rated: bool,
    speed: Named<Speed>,
    time_control: TimeControl,
    color: Option<ChallengeColor>,
    direction: Option<ChallengeDirection>,
    initial_fen: Option<String>,
    rematch_of: Option<String>,
}

fn challenge(object: &Object) -> Option<Challenge> {
    let id = game_id(object.get("id")?)?.to_string();
    // A status is checked for length and otherwise unused.
    optional(object, "status", |v| text(v, 20))?;
    let challenger = nullable_user(object, "challenger")?;
    let dest_user = nullable_user(object, "destUser")?;
    let variant = object.get("variant")?.as_object()?;
    let variant_key = text(variant.get("key")?, 30)?.to_string();
    let variant_name = optional(variant, "name", |v| text(v, 40))?.map(str::to_string);
    let rated = object.get("rated")?.as_bool()?;
    let speed = Named::from(text(object.get("speed")?, 20)?);
    let time_control = time_control(object.get("timeControl")?)?;
    let color = optional(object, "color", |v| {
        picklist(v, CHALLENGE_COLORS).and_then(ChallengeColor::from_key)
    })?;
    let direction = optional(object, "direction", |v| {
        v.as_str().and_then(ChallengeDirection::from_key)
    })?;
    let initial_fen = optional(object, "initialFen", |v| text(v, 100))?.map(str::to_string);
    let rematch_of = optional(object, "rematchOf", game_id)?.map(str::to_string);
    Some(Challenge {
        id,
        challenger,
        dest_user,
        variant_key,
        variant_name,
        rated,
        speed,
        time_control,
        color,
        direction,
        initial_fen,
        rematch_of,
    })
}

/// A `clock`, `correspondence` or `unlimited` time control, by its `type`.
fn time_control(value: &Value) -> Option<TimeControl> {
    let object = value.as_object()?;
    match object.get("type")?.as_str()? {
        "clock" => {
            let limit = optional(object, "limit", non_negative)?;
            let increment = optional(object, "increment", non_negative)?;
            Some(TimeControl::Clock {
                limit: limit.unwrap_or_else(|| Number::from(0)),
                increment: increment.unwrap_or_else(|| Number::from(0)),
            })
        }
        "correspondence" => {
            let days = optional(object, "daysPerTurn", non_negative)?;
            Some(TimeControl::Correspondence {
                days: days.unwrap_or_else(|| Number::from(0)),
            })
        }
        "unlimited" => Some(TimeControl::Unlimited),
        _ => None,
    }
}

/// The challenge a stream event carries, seen from
/// `account`'s side; None when the event is not a challenge event or does not match the schema.
pub fn read_challenge_event(account: &str, raw: &Value, now: i64) -> Option<ChallengeEvent> {
    let object = raw.as_object()?;
    let kind = picklist(
        object.get("type")?,
        &["challenge", "challengeCanceled", "challengeDeclined"],
    )?
    .to_string();
    let parsed = challenge(object.get("challenge")?.as_object()?)?;
    // `compat` is optional; a present one must be an object with an optional boolean `board`.
    let board_ok = match object.get("compat") {
        None => true,
        Some(compat) => {
            let compat = compat.as_object()?;
            let board = optional(compat, "board", Value::as_bool)?;
            board != Some(false)
        }
    };

    let ours = account.to_lowercase();
    let outgoing = parsed.direction == Some(ChallengeDirection::Out)
        || (parsed.direction.is_none()
            && parsed
                .challenger
                .as_ref()
                .is_some_and(|challenger| challenger.id.to_lowercase() == ours));
    let other = if outgoing {
        parsed.dest_user.as_ref()
    } else {
        parsed.challenger.as_ref()
    };
    let variant_name = parsed
        .variant_name
        .clone()
        .unwrap_or_else(|| parsed.variant_key.clone());
    let variant = Named::<Variant>::from(parsed.variant_key);
    let problem = if variant.played().is_none() {
        Some(format!("KChess cannot play {variant_name}."))
    } else if !board_ok {
        Some(format!(
            "Lichess does not let third-party apps play {} games.",
            parsed.speed
        ))
    } else {
        None
    };
    let opponent = PlayerRef {
        name: other
            .map(|user| user.name.clone())
            .unwrap_or_else(|| "Anyone".to_string()),
        rating: other.and_then(|user| user.rating.clone()),
        title: other.and_then(|user| user.title.clone()),
        provisional: other.and_then(|user| user.provisional),
        online: other.and_then(|user| user.online),
    };
    let initial_fen = parsed.initial_fen.clone().filter(|fen| fen != "startpos");
    let info = ChallengeInfo {
        id: parsed.id,
        account: account.to_string(),
        direction: if outgoing {
            ChallengeDirection::Out
        } else {
            ChallengeDirection::In
        },
        opponent,
        variant,
        variant_name,
        rated: parsed.rated,
        speed: parsed.speed,
        time_control: parsed.time_control,
        color: parsed.color.unwrap_or(ChallengeColor::Random),
        rematch_of: parsed.rematch_of,
        initial_fen,
        playable: problem.is_none(),
        problem,
        received_at: now,
    };
    Some(ChallengeEvent { kind, info })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Number, json};

    fn challenge(overrides: Value) -> Value {
        let mut challenge = json!({
            "id": "AbCd1234",
            "status": "created",
            "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
            "destUser": { "id": "alice", "name": "Alice", "rating": 1650 },
            "variant": { "key": "standard", "name": "Standard" },
            "rated": true,
            "speed": "rapid",
            "timeControl": { "type": "clock", "limit": 600, "increment": 5 },
            "color": "white",
        });
        for (key, value) in overrides.as_object().cloned().unwrap_or_default() {
            challenge[key] = value;
        }
        json!({ "type": "challenge", "challenge": challenge, "compat": { "board": true } })
    }

    #[test]
    fn reads_incoming_and_outgoing_challenges_from_either_accounts_point_of_view() {
        let incoming = read_challenge_event("Alice", &challenge(json!({})), 1000).unwrap();
        assert_eq!(incoming.info.direction, ChallengeDirection::In);
        assert_eq!(incoming.info.opponent.name, "Bob");
        assert_eq!(incoming.info.opponent.rating, Some(Number::from(1700)));
        assert_eq!(
            incoming.info.time_control,
            TimeControl::Clock {
                limit: Number::from(600),
                increment: Number::from(5)
            }
        );
        assert!(incoming.info.playable);
        assert_eq!(
            read_challenge_event("Bob", &challenge(json!({})), 1000)
                .unwrap()
                .info
                .direction,
            ChallengeDirection::Out
        );
        assert!(read_challenge_event("Alice", &json!({ "type": "gameStart" }), 0).is_none());
    }

    #[test]
    fn rejects_malformed_events_and_oversized_names() {
        assert!(read_challenge_event("Alice", &challenge(json!({ "id": "../../x" })), 0).is_none());
        let long = "x".repeat(200);
        assert!(
            read_challenge_event(
                "Alice",
                &challenge(json!({ "challenger": { "id": "b", "name": long } })),
                0
            )
            .is_none()
        );
    }

    #[test]
    fn marks_what_kchess_cannot_play() {
        let house = read_challenge_event(
            "Alice",
            &challenge(json!({ "variant": { "key": "crazyhouse", "name": "Crazyhouse" } })),
            0,
        )
        .unwrap()
        .info;
        assert!(
            house.playable,
            "Crazyhouse is played on the board's pockets"
        );
        let unknown = read_challenge_event(
            "Alice",
            &challenge(json!({ "variant": { "key": "bughouse", "name": "Bughouse" } })),
            0,
        )
        .unwrap()
        .info;
        assert!(!unknown.playable);
        assert!(unknown.problem.unwrap().contains("Bughouse"));
        let mut bullet = challenge(json!({}));
        bullet["compat"] = json!({ "board": false });
        assert!(
            !read_challenge_event("Alice", &bullet, 0)
                .unwrap()
                .info
                .playable
        );
    }

    fn event_of(overrides: Value) -> Option<ChallengeEvent> {
        read_challenge_event("Alice", &challenge(overrides), 0)
    }

    #[test]
    fn a_challenge_event_is_one_of_three_kinds() {
        for kind in ["challenge", "challengeCanceled", "challengeDeclined"] {
            let mut raw = challenge(json!({}));
            raw["type"] = json!(kind);
            let event = read_challenge_event("Alice", &raw, 0).unwrap();
            assert_eq!(event.kind, kind);
        }
        let mut raw = challenge(json!({}));
        raw["type"] = json!("challengeAccepted");
        assert!(read_challenge_event("Alice", &raw, 0).is_none());
    }

    #[test]
    fn a_color_is_white_black_or_random() {
        for color in ["white", "black", "random"] {
            let event = event_of(json!({ "color": color })).unwrap();
            assert_eq!(event.info.color.as_str(), color);
        }
        assert!(event_of(json!({ "color": "green" })).is_none());
        assert_eq!(event_of(json!({ "color": null })), None);
    }

    #[test]
    fn a_game_id_is_eight_to_twelve_letters_and_digits() {
        for id in ["AbCd1234", "AbCd1234Ef56"] {
            assert!(event_of(json!({ "id": id })).is_some(), "{id}");
        }
        for id in ["abcd-fgh", "abc", "AbCd123", "AbCd1234Ef567"] {
            assert!(event_of(json!({ "id": id })).is_none(), "{id}");
        }
        let rematch = |id: &str| event_of(json!({ "rematchOf": id }));
        assert_eq!(
            rematch("AbCd5678").unwrap().info.rematch_of.as_deref(),
            Some("AbCd5678")
        );
        assert!(rematch("abcd-fgh").is_none());
        assert!(rematch("abc").is_none());
    }

    #[test]
    fn every_kind_of_time_control_is_read() {
        let control = |time_control: Value| {
            event_of(json!({ "timeControl": time_control })).map(|event| event.info.time_control)
        };
        assert_eq!(
            control(json!({ "type": "correspondence", "daysPerTurn": 3 })),
            Some(TimeControl::Correspondence {
                days: Number::from(3)
            })
        );
        assert_eq!(
            control(json!({ "type": "correspondence" })),
            Some(TimeControl::Correspondence {
                days: Number::from(0)
            })
        );
        assert_eq!(
            control(json!({ "type": "unlimited" })),
            Some(TimeControl::Unlimited)
        );
        assert_eq!(
            control(json!({ "type": "clock" })),
            Some(TimeControl::Clock {
                limit: Number::from(0),
                increment: Number::from(0)
            })
        );
        assert_eq!(control(json!({ "type": "blitz" })), None);
    }

    #[test]
    fn a_start_position_is_no_initial_fen() {
        let fen = |initial: &str| {
            event_of(json!({ "initialFen": initial })).and_then(|event| event.info.initial_fen)
        };
        assert_eq!(fen("startpos"), None);
        assert_eq!(
            fen("8/8/8/8/8/8/8/k1K5 w - - 0 1").as_deref(),
            Some("8/8/8/8/8/8/8/k1K5 w - - 0 1")
        );
    }
}
