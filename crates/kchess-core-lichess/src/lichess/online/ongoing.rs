use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};

use crate::lichess::decode::{Loose, Object, object};

use super::super::challenges::PlayerRef;
use super::state::{OngoingGame, State};
use kchess_contracts::error::CoreError;
use kchess_domain::online_game::server::GameRef;

#[derive(Default)]
pub(crate) struct Checking {
    pub(crate) account: String,
    pub(crate) auth_required: bool,
    pub(crate) error: Option<CoreError>,
    pub(crate) elsewhere: std::collections::BTreeSet<String>,
    pub(crate) others_unchecked: bool,
    pub(crate) began: u64,
}

pub(crate) fn finished_check(st: &State, handle_id: u64) -> bool {
    st.game_controller
        .as_ref()
        .is_some_and(|controller| controller.id == handle_id)
}

#[derive(Deserialize)]
pub(crate) struct NowPlaying {
    #[serde(rename = "nowPlaying")]
    pub(crate) now_playing: Vec<PlayingGame>,
}

#[derive(Default)]
pub(crate) struct PlayingGame {
    pub(crate) fields: PlayingFields,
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
    pub(crate) fn id(&self) -> Option<&str> {
        self.fields.game_id.0.as_deref()
    }
}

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

#[derive(Default, Deserialize)]
#[serde(default)]
struct PlayingOpponent {
    ai: Loose<Number>,
    username: Loose<String>,
    rating: Loose<Number>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct VariantKey {
    key: Loose<String>,
}

fn computer_level(opponent: &PlayingOpponent) -> Option<&Number> {
    opponent
        .ai
        .0
        .as_ref()
        .filter(|level| level.as_f64().is_some_and(|level| level != 0.0))
}

pub(crate) fn ongoing_game(playing: &PlayingGame, account: &str) -> OngoingGame {
    let game = &playing.fields;
    let opponent = game.opponent.0.as_ref();
    let name = match opponent.and_then(computer_level) {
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

    fn as_the_replaced_reader_read(game: &Value, account: &str) -> OngoingGame {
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

    fn lichess_documented_entry() -> Value {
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
        let game = read(&lichess_documented_entry());
        assert_eq!(game.game_id, "rCRw1AuO");
        assert_eq!(game.opponent.name, "Philippe");
        assert_eq!(game.opponent.rating, Some(1790.into()));
        assert_eq!(game.last_move.as_deref(), Some("b8c6"));
        assert_eq!(game.seconds_left, Some(1_209_600.into()));
        assert_eq!(game.speed.as_str(), "correspondence");
        assert!(game.playable && !game.is_my_turn && !game.rated);
        assert_eq!(
            game,
            as_the_replaced_reader_read(&lichess_documented_entry(), "Alice")
        );
    }

    #[test]
    fn a_listing_must_hold_a_list_of_games() {
        let listing = |raw: Value| {
            serde_json::from_value::<Object<NowPlaying>>(raw)
                .unwrap()
                .0
                .map(|playing| playing.now_playing.len())
        };
        assert_eq!(
            listing(json!({ "nowPlaying": [lichess_documented_entry(), 7] })),
            Some(2)
        );
        assert_eq!(listing(json!({ "nowPlaying": [] })), Some(0));
        for invalid in [
            json!({}),
            json!({ "nowPlaying": null }),
            json!({ "nowPlaying": {} }),
            json!([[lichess_documented_entry()]]),
            json!(null),
        ] {
            assert_eq!(listing(invalid.clone()), None, "{invalid}");
        }
        let odd: PlayingGame = serde_json::from_value(json!(7)).unwrap();
        assert_eq!(odd.id(), None);
        assert_eq!(
            ongoing_game(&odd, "Alice"),
            as_the_replaced_reader_read(&json!(7), "Alice")
        );
    }
}
