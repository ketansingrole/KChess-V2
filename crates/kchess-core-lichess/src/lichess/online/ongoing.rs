use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};

use crate::lichess::decode::{Loose, Object, object};

use super::super::challenges::PlayerRef;
use super::state::{OngoingGame, State};
use kchess_contracts::error::CoreError;
use kchess_domain::online_game::server::GameRef;

/// `checking` of a resume: the account being checked, whether it lacked a login, and the failure
/// to report if no account has a game.
#[derive(Default)]
pub(crate) struct Checking {
    pub(crate) account: String,
    pub(crate) auth_required: bool,
    pub(crate) error: Option<CoreError>,
    /// The real-time games found beside the board's (`State::elsewhere`).
    pub(crate) elsewhere: std::collections::BTreeSet<String>,
    /// Accounts besides this one are unchecked (later in the order, or their check failed).
    pub(crate) others_unchecked: bool,
    /// `State::elsewhere_changes` when the check began.
    pub(crate) began: u64,
}

/// `finished()` of a game controller: the stream it belongs to is still the current one.
pub(crate) fn finished_check(st: &State, handle_id: u64) -> bool {
    st.game_controller
        .as_ref()
        .is_some_and(|controller| controller.id == handle_id)
}

/// `GET /api/account/playing`: the games the account has in progress.
#[derive(Deserialize)]
pub(crate) struct NowPlaying {
    #[serde(rename = "nowPlaying")]
    pub(crate) now_playing: Vec<PlayingGame>,
}

/// One game of `nowPlaying`. Any JSON reads as one: what is not an object has none of the
/// fields, and a field of another type reads as absent.
#[derive(Default)]
pub(crate) struct PlayingGame {
    pub(crate) fields: PlayingFields,
    /// What the board and the help lock read of it: its speed and whether the Board API plays it.
    pub(crate) game: GameRef,
}

impl<'de> Deserialize<'de> for PlayingGame {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(deserializer)?;
        Ok(PlayingGame {
            fields: object(&raw).unwrap_or_default(),
            game: GameRef::read(&raw),
        })
    }
}

impl PlayingGame {
    /// Its game id, when Lichess sent one as text.
    pub(crate) fn id(&self) -> Option<&str> {
        self.fields.game_id.0.as_deref()
    }
}

/// The fields of a `nowPlaying` game the list of games in progress shows.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct PlayingFields {
    game_id: Loose<String>,
    opponent: Object<PlayingOpponent>,
    color: Loose<String>,
    fen: Loose<String>,
    last_move: Loose<String>,
    is_my_turn: Loose<bool>,
    seconds_left: Loose<Number>,
    variant: Object<VariantKey>,
    speed: Loose<String>,
    rated: Loose<bool>,
    tournament_id: Loose<String>,
}

/// A `nowPlaying` game's opponent: a player, or Lichess's computer at level `ai`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct PlayingOpponent {
    ai: Loose<Number>,
    username: Loose<String>,
    rating: Loose<Number>,
}

/// `{ "key": … }`, as Lichess names a variant.
#[derive(Default, Deserialize)]
#[serde(default)]
struct VariantKey {
    key: Loose<String>,
}

pub(crate) fn ongoing_game(playing: &PlayingGame, account: &str) -> OngoingGame {
    let game = &playing.fields;
    let opponent = game.opponent.0.as_ref();
    // Level 0 is no level: the opponent is a player.
    let ai = opponent
        .and_then(|opponent| opponent.ai.0.as_ref())
        .filter(|level| level.as_f64().is_some_and(|level| level != 0.0));
    let name = match ai {
        Some(level) => format!("Stockfish level {level}"),
        None => opponent
            .and_then(|opponent| opponent.username.0.clone())
            .unwrap_or_else(|| "Opponent".to_string()),
    };
    OngoingGame {
        game_id: game.game_id.0.clone().unwrap_or_default(),
        account: account.to_string(),
        opponent: PlayerRef {
            name,
            rating: opponent.and_then(|opponent| opponent.rating.0.clone()),
            title: None,
            provisional: None,
            online: None,
        },
        color: game
            .color
            .0
            .as_deref()
            .and_then(kchess_domain::color::from_name),
        fen: game.fen.0.clone().unwrap_or_default(),
        last_move: game.last_move.0.clone().filter(|mv| !mv.is_empty()),
        is_my_turn: game.is_my_turn.0.unwrap_or(false),
        seconds_left: game.seconds_left.0.clone(),
        variant: game
            .variant
            .0
            .as_ref()
            .and_then(|variant| variant.key.0.as_deref())
            .unwrap_or("standard")
            .into(),
        speed: game.speed.0.as_deref().unwrap_or("").into(),
        rated: game.rated.0.unwrap_or(false),
        tournament_id: game.tournament_id.0.clone(),
        playable: playing.game.board_compatible(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The reader this replaced, which picked each field from the JSON: the records must read
    /// every answer as it did.
    fn by_value(game: &Value, account: &str) -> OngoingGame {
        let text = |value: &Value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let opponent = &game["opponent"];
        let ai = opponent["ai"]
            .as_f64()
            .filter(|level| *level != 0.0)
            .is_some();
        let name = if ai {
            format!("Stockfish level {}", text(&opponent["ai"]))
        } else {
            opponent["username"]
                .as_str()
                .unwrap_or("Opponent")
                .to_string()
        };
        OngoingGame {
            game_id: game["gameId"].as_str().unwrap_or("").to_string(),
            account: account.to_string(),
            opponent: PlayerRef {
                name,
                rating: opponent["rating"].as_number().cloned(),
                title: None,
                provisional: None,
                online: None,
            },
            color: game["color"]
                .as_str()
                .and_then(kchess_domain::color::from_name),
            fen: game["fen"].as_str().unwrap_or("").to_string(),
            last_move: game["lastMove"]
                .as_str()
                .filter(|mv| !mv.is_empty())
                .map(str::to_string),
            is_my_turn: game["isMyTurn"].as_bool().unwrap_or(false),
            seconds_left: game["secondsLeft"].as_number().cloned(),
            variant: game["variant"]["key"].as_str().unwrap_or("standard").into(),
            speed: game["speed"].as_str().unwrap_or("").into(),
            rated: game["rated"].as_bool().unwrap_or(false),
            tournament_id: game["tournamentId"].as_str().map(str::to_string),
            playable: GameRef::read(game).board_compatible(),
        }
    }

    fn read(game: &Value) -> OngoingGame {
        let playing: PlayingGame = serde_json::from_value(game.clone()).unwrap();
        ongoing_game(&playing, "Alice")
    }

    /// A `nowPlaying` entry as Lichess sends it (its API documentation's example).
    fn recorded() -> Value {
        json!({
            "gameId": "rCRw1AuO",
            "fullId": "rCRw1AuOvonq",
            "color": "black",
            "fen": "r1bqkbnr/pppp2pp/2n1pp2/8/8/3PP3/PPPB1PPP/RN1QKBNR w KQkq - 2 4",
            "hasMoved": true,
            "isMyTurn": false,
            "lastMove": "b8c6",
            "opponent": { "id": "philippe", "rating": 1790, "username": "Philippe" },
            "perf": "correspondence",
            "rated": false,
            "secondsLeft": 1209600,
            "source": "friend",
            "speed": "correspondence",
            "variant": { "key": "standard", "name": "Standard" },
            "compat": { "bot": false, "board": true }
        })
    }

    #[test]
    fn a_recorded_game_reads_every_field() {
        let game = read(&recorded());
        assert_eq!(game.game_id, "rCRw1AuO");
        assert_eq!(game.opponent.name, "Philippe");
        assert_eq!(game.opponent.rating, Some(1790.into()));
        assert_eq!(game.last_move.as_deref(), Some("b8c6"));
        assert_eq!(game.seconds_left, Some(1_209_600.into()));
        assert_eq!(game.speed.as_str(), "correspondence");
        assert!(game.playable && !game.is_my_turn && !game.rated);
        assert_eq!(game, by_value(&recorded(), "Alice"));
    }

    #[test]
    fn missing_and_odd_fields_fall_back_as_before() {
        let changed = |key: &str, value: Value| {
            let mut game = recorded();
            match value {
                Value::Null if key.starts_with('-') => {
                    game.as_object_mut().unwrap().remove(&key[1..]);
                }
                value => game[key] = value,
            }
            game
        };
        let mut cases = vec![
            json!({}),
            json!(null),
            json!([]),
            json!("rCRw1AuO"),
            json!(["rCRw1AuO", { "username": "Philippe" }]),
        ];
        for key in [
            "gameId",
            "color",
            "fen",
            "lastMove",
            "isMyTurn",
            "secondsLeft",
            "variant",
            "speed",
            "rated",
            "tournamentId",
            "opponent",
            "compat",
        ] {
            cases.push(changed(&format!("-{key}"), Value::Null));
            for odd in [
                json!(null),
                json!(7),
                json!(2.5),
                json!(""),
                json!("white"),
                json!(true),
                json!([]),
                json!(["key"]),
                json!({}),
            ] {
                cases.push(changed(key, odd));
            }
        }
        for opponent in [
            json!({ "ai": 3, "username": "A.I. level 3" }),
            json!({ "ai": 0, "username": "Bob", "rating": 1500.5 }),
            json!({ "ai": 3.5 }),
            json!({ "ai": 3.0 }),
            json!({ "ai": -1 }),
            json!({ "ai": 1e20 }),
            json!({ "ai": "3", "username": 7 }),
            json!({ "ai": null, "rating": "1500" }),
            json!(["Bob", 1500]),
        ] {
            cases.push(changed("opponent", opponent));
        }
        cases.push(changed("variant", json!({ "key": "chess960" })));
        cases.push(changed("variant", json!({ "key": 960 })));
        cases.push(changed("variant", json!(["chess960"])));
        cases.push(changed("tournamentId", json!("abcd1234")));
        for case in &cases {
            assert_eq!(read(case), by_value(case, "Alice"), "{case}");
        }
        // The fallbacks, spelled out.
        let empty = read(&json!({}));
        assert_eq!(
            (empty.game_id.as_str(), empty.opponent.name.as_str()),
            ("", "Opponent")
        );
        assert_eq!(empty.variant.as_str(), "standard");
        assert!(empty.playable && empty.last_move.is_none() && empty.color.is_none());
        let ai = read(&changed("opponent", json!({ "ai": 3, "username": "x" })));
        assert_eq!(ai.opponent.name, "Stockfish level 3");
    }

    #[test]
    fn a_listing_must_hold_a_list_of_games() {
        let listing = |raw: Value| {
            serde_json::from_value::<Object<NowPlaying>>(raw)
                .unwrap()
                .0
                .map(|playing| playing.now_playing.len())
        };
        assert_eq!(listing(json!({ "nowPlaying": [recorded(), 7] })), Some(2));
        assert_eq!(listing(json!({ "nowPlaying": [] })), Some(0));
        for invalid in [
            json!({}),
            json!({ "nowPlaying": null }),
            json!({ "nowPlaying": {} }),
            json!([[recorded()]]),
            json!(null),
        ] {
            assert_eq!(listing(invalid.clone()), None, "{invalid}");
        }
        // An entry that is not an object reads as a game with none of the fields.
        let odd: PlayingGame = serde_json::from_value(json!(7)).unwrap();
        assert_eq!(odd.id(), None);
        assert_eq!(ongoing_game(&odd, "Alice"), by_value(&json!(7), "Alice"));
    }
}
