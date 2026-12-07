//! Validation of Lichess board-API events. The schema: an object is anything with the keys (arrays
//! included, their indices as keys), unknown keys pass through, an optional key may be absent but
//! not null, and the event's `type` picks the schema.

use serde_json::{Map, Value};

use kchess_domain::{js, rules};

const UNREADABLE: &str = "Lichess sent an unreadable game event. Reconnect to refresh the board.";
const INVALID_MOVES: &str = "Lichess sent an invalid move list.";

/// The event types the validator knows; other types are ignored by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    GameState,
    GameFull,
    GameStart,
    GameFinish,
    OpponentGone,
    ChatLine,
    Challenge,
    ChallengeCanceled,
    ChallengeDeclined,
}

impl EventKind {
    /// Every kind, with the `type` Lichess names it by.
    pub const ALL: [(EventKind, &'static str); 9] = [
        (EventKind::GameState, "gameState"),
        (EventKind::GameFull, "gameFull"),
        (EventKind::GameStart, "gameStart"),
        (EventKind::GameFinish, "gameFinish"),
        (EventKind::OpponentGone, "opponentGone"),
        (EventKind::ChatLine, "chatLine"),
        (EventKind::Challenge, "challenge"),
        (EventKind::ChallengeCanceled, "challengeCanceled"),
        (EventKind::ChallengeDeclined, "challengeDeclined"),
    ];

    /// The kind Lichess names `key`; `None` for any other `type`.
    pub fn from_key(key: &str) -> Option<EventKind> {
        EventKind::ALL
            .iter()
            .find(|(_, name)| *name == key)
            .map(|(kind, _)| *kind)
    }

    /// The kind of a validated event; `None` for one without a known `type`.
    pub fn of(event: &Value) -> Option<EventKind> {
        event["type"].as_str().and_then(EventKind::from_key)
    }

    /// A challenge made, cancelled or declined: the challenge inbox reads it.
    pub fn is_challenge(self) -> bool {
        matches!(
            self,
            EventKind::Challenge | EventKind::ChallengeCanceled | EventKind::ChallengeDeclined
        )
    }
}

/// What a value must be.
enum Check {
    /// A string of at most this many UTF-16 units.
    Str(usize),
    /// A game id: 8 to 12 letters and digits.
    Id,
    /// A finite number.
    Num,
    /// A finite number, not negative.
    Clock,
    Bool,
    /// One of these strings.
    Pick(&'static [&'static str]),
    /// null, or what the inner schema accepts.
    Nullable(&'static Check),
    /// A loose object with these entries.
    Object(&'static [Field]),
}

/// One entry of a loose object: `required` entries must be present; optional ones may be absent.
struct Field {
    key: &'static str,
    required: bool,
    check: Check,
}

const fn req(key: &'static str, check: Check) -> Field {
    Field {
        key,
        required: true,
        check,
    }
}

const fn opt(key: &'static str, check: Check) -> Field {
    Field {
        key,
        required: false,
        check,
    }
}

const PLAYER: &[Field] = &[
    opt("id", Check::Str(usize::MAX)),
    opt("name", Check::Str(usize::MAX)),
    opt("rating", Check::Num),
    opt("title", Check::Nullable(&Check::Str(8))),
    opt("aiLevel", Check::Num),
];

/// Lichess sends `"id": null` for an AI opponent.
const GAME_OPPONENT: &[Field] = &[
    opt("username", Check::Str(usize::MAX)),
    opt("id", Check::Nullable(&Check::Str(usize::MAX))),
];

const GAME: &[Field] = &[
    req("gameId", Check::Id),
    opt("color", Check::Pick(&["white", "black"])),
    opt("opponent", Check::Object(GAME_OPPONENT)),
];

const EXPIRATION: &[Field] = &[
    req("idleMillis", Check::Clock),
    req("millisToMove", Check::Clock),
];

/// The game state, with or without its `type`.
const STATE: &[Field] = &[
    req("moves", Check::Str(10_000)),
    req("status", Check::Str(usize::MAX)),
    opt("wtime", Check::Clock),
    opt("btime", Check::Clock),
    opt("winc", Check::Clock),
    opt("binc", Check::Clock),
    opt("winner", Check::Pick(&["white", "black"])),
    opt("wdraw", Check::Bool),
    opt("bdraw", Check::Bool),
    opt("wtakeback", Check::Bool),
    opt("btakeback", Check::Bool),
    opt("expiration", Check::Object(EXPIRATION)),
];

const CLOCK_OBJECT: &[Field] = &[opt("initial", Check::Clock), opt("increment", Check::Clock)];

const FULL: &[Field] = &[
    req("id", Check::Id),
    req("white", Check::Object(PLAYER)),
    req("black", Check::Object(PLAYER)),
    opt("variant", Check::Object(&[req("key", Check::Str(30))])),
    opt("speed", Check::Str(20)),
    opt("initialFen", Check::Str(120)),
    opt("clock", Check::Nullable(&Check::Object(CLOCK_OBJECT))),
    opt("daysPerTurn", Check::Clock),
    opt("tournamentId", Check::Str(20)),
    req("state", Check::Object(STATE)),
];

const CHALLENGE: &[Field] = &[req("challenge", Check::Object(&[req("id", Check::Id)]))];

const GAME_EVENT: &[Field] = &[req("game", Check::Object(GAME))];

const OPPONENT_GONE: &[Field] = &[
    req("gone", Check::Bool),
    opt("claimWinInSeconds", Check::Clock),
];

const CHAT_LINE: &[Field] = &[
    req("username", Check::Str(40)),
    req("text", Check::Str(400)),
    req("room", Check::Str(usize::MAX)),
];

/// The entries an event of this type must have, by its `type`.
fn entries_of_type(kind: EventKind) -> &'static [Field] {
    match kind {
        EventKind::GameState => STATE,
        EventKind::GameFull => FULL,
        EventKind::GameStart | EventKind::GameFinish => GAME_EVENT,
        EventKind::OpponentGone => OPPONENT_GONE,
        EventKind::ChatLine => CHAT_LINE,
        EventKind::Challenge | EventKind::ChallengeCanceled | EventKind::ChallengeDeclined => {
            CHALLENGE
        }
    }
}

/// An object, or an array with its indices as keys.
fn entries(input: &Value) -> Option<Map<String, Value>> {
    match input {
        Value::Object(map) => Some(map.clone()),
        Value::Array(items) => Some(
            items
                .iter()
                .enumerate()
                .map(|(i, item)| (i.to_string(), item.clone()))
                .collect(),
        ),
        _ => None,
    }
}

/// The loose object `input` must be, with its output (unknown entries kept as they are).
fn object(input: &Value, fields: &[Field]) -> Option<Map<String, Value>> {
    let entries = entries(input)?;
    let mut out = Map::new();
    for field in fields {
        match entries.get(field.key) {
            Some(value) => {
                out.insert(field.key.to_string(), check(value, &field.check)?);
            }
            None if field.required => return None,
            None => {}
        }
    }
    for (key, value) in &entries {
        if !fields.iter().any(|field| field.key == key.as_str()) {
            out.insert(key.clone(), value.clone());
        }
    }
    Some(out)
}

/// The output of `value` under `check`, or None when the schema rejects it.
fn check(value: &Value, schema: &Check) -> Option<Value> {
    let accepted = |ok: bool| ok.then(|| value.clone());
    match schema {
        Check::Str(max) => accepted(
            value
                .as_str()
                .is_some_and(|text| js::utf16_len(text) <= *max),
        ),
        Check::Id => accepted(value.as_str().is_some_and(is_game_id)),
        Check::Num => accepted(value.is_number()),
        Check::Clock => accepted(value.as_f64().is_some_and(|n| n >= 0.0)),
        Check::Bool => accepted(value.is_boolean()),
        Check::Pick(options) => {
            accepted(value.as_str().is_some_and(|text| options.contains(&text)))
        }
        Check::Nullable(inner) => {
            if value.is_null() {
                Some(Value::Null)
            } else {
                check(value, inner)
            }
        }
        Check::Object(fields) => object(value, fields).map(Value::Object),
    }
}

/// The event, or None when it is not one this client reads (no `type`,
/// or an unknown one); an error when a recognized event is malformed.
pub fn validate(raw: &Value) -> Result<Option<Value>, String> {
    let Value::Object(map) = raw else {
        return Ok(None);
    };
    let Some(kind) = map.get("type") else {
        return Ok(None);
    };
    if EventKind::from_key(&js::to_string(Some(kind))).is_none() {
        return Ok(None);
    }
    let fields = kind
        .as_str()
        .and_then(EventKind::from_key)
        .map(entries_of_type)
        .ok_or_else(|| UNREADABLE.to_string())?;
    let event = object(raw, fields).ok_or_else(|| UNREADABLE.to_string())?;
    let moves = match kind.as_str() {
        Some("gameState") => event.get("moves"),
        Some("gameFull") => event.get("state").and_then(|state| state.get("moves")),
        _ => None,
    };
    if let Some(moves) = moves
        .and_then(Value::as_str)
        .filter(|moves| !moves.is_empty())
        && !moves_are_valid(moves)
    {
        return Err(INVALID_MOVES.to_string());
    }
    Ok(Some(Value::Object(event)))
}

/// Every space-separated move is UCI or a crazyhouse drop (`P@e4`).
fn moves_are_valid(moves: &str) -> bool {
    let trimmed = js::trim(moves);
    !trimmed.is_empty()
        && trimmed
            .split(js::is_space)
            .filter(|token| !token.is_empty())
            .all(|token| rules::is_uci_text(token) || rules::is_drop_text(token))
}

/// 8 to 12 letters and digits.
fn is_game_id(text: &str) -> bool {
    (8..=12).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn game_state_moves_are_checked_as_uci_or_drops() {
        let state =
            |moves: &str| json!({ "type": "gameState", "moves": moves, "status": "started" });
        assert!(validate(&state("e2e4 e7e5 e7e8q P@e4")).unwrap().is_some());
        assert!(validate(&state("")).unwrap().is_some());
        assert_eq!(validate(&state("e2e4 garbage")).unwrap_err(), INVALID_MOVES);
        assert_eq!(validate(&state("   ")).unwrap_err(), INVALID_MOVES);
    }

    #[test]
    fn unknown_or_untyped_events_are_ignored() {
        assert_eq!(validate(&json!({ "type": "futureEvent" })).unwrap(), None);
        assert_eq!(validate(&json!(["gameState"])).unwrap(), None);
        assert_eq!(validate(&json!({ "moves": "e2e4" })).unwrap(), None);
    }

    #[test]
    fn a_game_against_the_lichess_ai_starts_with_a_null_opponent_id() {
        // Rejecting it as unreadable kept games against the AI from opening.
        let start = json!({
            "type": "gameStart",
            "game": {
                "gameId": "Abcdefgh",
                "color": "white",
                "opponent": { "id": null, "username": "A.I. level 3", "ai": 3 },
            },
        });
        assert!(validate(&start).unwrap().is_some());
    }

    #[test]
    fn arrays_read_as_objects_and_optional_keys_reject_null() {
        let full = json!({
            "type": "gameFull",
            "id": "Abcdefgh1",
            "white": [],
            "black": {},
            "state": { "moves": "", "status": "started" },
        });
        let event = validate(&full).unwrap().unwrap();
        assert_eq!(event["white"], json!({}));
        let bad_speed = json!({
            "type": "gameFull",
            "id": "Abcdefgh1",
            "white": {},
            "black": {},
            "speed": null,
            "state": { "moves": "", "status": "started" },
        });
        assert_eq!(validate(&bad_speed).unwrap_err(), UNREADABLE);
    }

    #[test]
    fn an_event_is_named_by_its_type_and_challenges_go_to_the_inbox() {
        assert_eq!(
            EventKind::of(&json!({ "type": "gameStart" })),
            Some(EventKind::GameStart)
        );
        assert_eq!(EventKind::of(&json!({ "type": "nope" })), None);
        assert_eq!(EventKind::of(&json!({})), None);
        let inbox: Vec<EventKind> = EventKind::ALL
            .iter()
            .map(|(kind, _)| *kind)
            .filter(|kind| kind.is_challenge())
            .collect();
        assert_eq!(
            inbox,
            [
                EventKind::Challenge,
                EventKind::ChallengeCanceled,
                EventKind::ChallengeDeclined
            ]
        );
    }
}
