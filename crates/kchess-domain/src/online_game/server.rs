//! What Lichess's board streams send about a game, as the online game reads it. A field of an
//! unexpected type reads as absent, so one odd field never loses the rest of the event. The core
//! reads each event once and sends it on typed (`online:event`); an absent field crosses as `null`.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::model::ChatRoom;
use crate::color::{self, Color};
use crate::js;
use crate::named::Named;
use crate::perf::Speed;
use crate::records::games::GameStatus;

/// A field read as `T`, absent when it is missing, null, or of another type.
fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

/// A side read by its name (`white`, `black`), absent when it is missing, null or anything else.
fn lenient_color<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Color>, D::Error> {
    Ok(Value::deserialize(deserializer)?
        .as_str()
        .and_then(color::from_name))
}

/// One event of the game or event stream; a type the game has no use for is `Other`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerEvent {
    GameStart {
        #[serde(default, deserialize_with = "lenient")]
        game: Option<GameRef>,
    },
    GameFinish {
        #[serde(default, deserialize_with = "lenient")]
        game: Option<GameRef>,
    },
    OpponentGone(OpponentGone),
    ChatLine(ChatLine),
    GameFull(Box<GameFull>),
    GameState(GameState),
    #[default]
    #[serde(other)]
    Other,
}

impl ServerEvent {
    /// The event a stream's JSON is; `Other` when it is not one the game reads.
    pub fn read(event: &Value) -> ServerEvent {
        ServerEvent::deserialize(event).unwrap_or_default()
    }

    /// The event as one game's stream reports it: its `id` is that game's, whatever it said.
    pub fn for_game(mut self, game_id: &str) -> ServerEvent {
        let id = Some(game_id.to_string());
        match &mut self {
            ServerEvent::OpponentGone(event) => event.id = id,
            ServerEvent::ChatLine(event) => event.id = id,
            ServerEvent::GameFull(event) => event.id = id,
            ServerEvent::GameState(event) => event.id = id,
            ServerEvent::GameStart { .. } | ServerEvent::GameFinish { .. } | ServerEvent::Other => {
            }
        }
        self
    }
}

/// The game a `gameStart` or `gameFinish` names.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameRef {
    #[serde(default, deserialize_with = "lenient")]
    pub game_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub speed: Option<Named<Speed>>,
    #[serde(
        default,
        deserialize_with = "lenient_color",
        serialize_with = "color::option_by_name::serialize"
    )]
    #[schemars(with = "Option<color::ColorName>")]
    pub color: Option<Color>,
    #[serde(default, deserialize_with = "lenient")]
    pub rated: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub opponent: Option<Opponent>,
    #[serde(
        default,
        deserialize_with = "lenient_color",
        serialize_with = "color::option_by_name::serialize"
    )]
    #[schemars(with = "Option<color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(default, deserialize_with = "lenient")]
    pub status: Option<Status>,
    #[serde(default, deserialize_with = "lenient")]
    pub compat: Option<Compat>,
}

impl GameRef {
    /// A game as Lichess describes it in a `gameStart` or a list of games in progress
    /// (`nowPlaying`).
    pub fn read(game: &Value) -> GameRef {
        GameRef::deserialize(game).unwrap_or_default()
    }

    pub fn correspondence(&self) -> bool {
        self.speed
            .as_ref()
            .is_some_and(|speed| *speed == Speed::Correspondence)
    }

    /// Whether the Board API can play it; a game started on another device may not be.
    pub fn board_compatible(&self) -> bool {
        self.compat.as_ref().and_then(|compat| compat.board) != Some(false)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct Opponent {
    #[serde(default, deserialize_with = "lenient")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub username: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[schemars(rename = "ServerStatus")]
pub struct Status {
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<Named<GameStatus>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct Compat {
    #[serde(default, deserialize_with = "lenient")]
    pub board: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpponentGone {
    #[serde(default, deserialize_with = "lenient")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub gone: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub claim_win_in_seconds: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[schemars(rename = "ServerChatLine")]
pub struct ChatLine {
    #[serde(default, deserialize_with = "lenient")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub room: Option<ChatRoom>,
    #[serde(default, deserialize_with = "lenient")]
    pub username: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub text: Option<String>,
}

/// A `gameState`, or the `state` of a `gameFull`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    #[serde(default, deserialize_with = "lenient")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub moves: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub wtime: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub btime: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        deserialize_with = "lenient_color",
        serialize_with = "color::option_by_name::serialize"
    )]
    #[schemars(with = "Option<color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(default, deserialize_with = "lenient")]
    pub wdraw: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub bdraw: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub wtakeback: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub btakeback: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub expiration: Option<Expiration>,
}

impl GameState {
    /// The side (`white` or `black`) offers a draw.
    pub(crate) fn draw(&self, white: bool) -> bool {
        if white { self.wdraw } else { self.bdraw }.unwrap_or(false)
    }

    /// The side (`white` or `black`) asks to take back a move.
    pub(crate) fn takeback(&self, white: bool) -> bool {
        if white {
            self.wtakeback
        } else {
            self.btakeback
        }
        .unwrap_or(false)
    }

    /// The game goes on: no status yet, or `created` or `started`.
    pub(crate) fn running(&self) -> bool {
        self.status.as_ref().is_none_or(|status| {
            status.as_str().is_empty() || status.known().is_some_and(GameStatus::in_progress)
        })
    }
}

/// The first-move timer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Expiration {
    #[serde(default, deserialize_with = "lenient")]
    pub millis_to_move: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub idle_millis: Option<f64>,
}

/// The first event of a game's stream: the game and its state.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameFull {
    #[serde(default, deserialize_with = "lenient")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub clock: Option<Clock>,
    #[serde(default, deserialize_with = "lenient")]
    pub rated: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub speed: Option<Named<Speed>>,
    #[serde(default, deserialize_with = "lenient")]
    pub days_per_turn: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub tournament_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub variant: Option<VariantKey>,
    #[serde(default, deserialize_with = "lenient")]
    pub initial_fen: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub white: Option<Player>,
    #[serde(default, deserialize_with = "lenient")]
    pub black: Option<Player>,
    #[serde(default, deserialize_with = "lenient")]
    pub state: Option<GameState>,
}

/// A real-time game's clock, in milliseconds.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[schemars(rename = "ServerClock")]
pub struct Clock {
    #[serde(default, deserialize_with = "lenient")]
    pub initial: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub increment: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct VariantKey {
    #[serde(default, deserialize_with = "lenient")]
    pub key: Option<String>,
}

/// A side of a `gameFull`: a Lichess account, or Stockfish at a level.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    #[serde(default, deserialize_with = "lenient")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub rating: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub ai_level: Option<f64>,
}

impl Player {
    /// How the board names the player: the account, Stockfish's level, or "Opponent".
    pub(crate) fn shown_name(&self) -> String {
        match (&self.name, self.ai_level) {
            (Some(name), _) => name.clone(),
            (None, Some(level)) if level != 0.0 && !level.is_nan() => {
                format!("Stockfish level {}", js::number_to_string(level))
            }
            _ => "Opponent".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_odd_field_reads_as_absent_and_keeps_the_rest() {
        let event = ServerEvent::read(&json!({
            "type": "gameState", "moves": "e2e4", "wtime": "soon", "btime": 1000, "wdraw": 1,
        }));
        let ServerEvent::GameState(state) = event else {
            panic!("a game state: {event:?}");
        };
        assert_eq!(state.moves.as_deref(), Some("e2e4"));
        assert_eq!((state.wtime, state.btime), (None, Some(1000.)));
        assert!(!state.draw(true));
    }

    /// What the core sends on reads back as the event it read: the window sees what the core saw.
    #[test]
    fn an_event_crosses_as_text_unchanged() {
        let events = [
            json!({ "type": "gameStart", "game": { "gameId": "a", "speed": "blitz",
                "compat": { "board": true }, "opponent": { "username": "B" } } }),
            json!({ "type": "gameFinish", "game": { "gameId": "a", "winner": "white" } }),
            json!({ "type": "gameFull", "id": "a", "rated": true, "initialFen": "startpos",
                "white": { "name": "W", "rating": 1500 }, "black": { "aiLevel": 3 },
                "clock": { "initial": 180000, "increment": 2000 },
                "state": { "moves": "e2e4", "wtime": 1, "status": "started" } }),
            json!({ "type": "gameState", "moves": "", "wdraw": true,
                "expiration": { "millisToMove": 30000 } }),
            json!({ "type": "chatLine", "room": "player", "username": "B", "text": "hi" }),
            json!({ "type": "opponentGone", "gone": true, "claimWinInSeconds": 10 }),
            json!({ "type": "challenge" }),
        ];
        for raw in events {
            let event = ServerEvent::read(&raw);
            let text = serde_json::to_string(&event).unwrap();
            let back: ServerEvent = serde_json::from_str(&text).unwrap();
            assert_eq!(back, event, "{text}");
        }
    }

    /// A status, winner and colour cross as the words Lichess sent. A status Lichess adds later
    /// is kept as it came, and a side that is not `white` or `black` reads as none, as it did
    /// when `color::from_name` read it later: neither loses the event.
    #[test]
    fn a_status_and_a_side_keep_their_words() {
        let raw = json!({ "type": "gameState", "moves": "e2e4", "status": "outoftime",
            "winner": "black" });
        let ServerEvent::GameState(state) = ServerEvent::read(&raw) else {
            panic!("a game state");
        };
        assert_eq!(state.status, Some(Named::Known(GameStatus::OutOfTime)));
        assert_eq!(state.winner, Some(Color::Black));
        let text = serde_json::to_value(&state).unwrap();
        assert_eq!(
            (&text["status"], &text["winner"]),
            (&raw["status"], &raw["winner"])
        );

        let raw = json!({ "type": "gameState", "moves": "e2e4", "status": "someNewEnding",
            "winner": "green" });
        let ServerEvent::GameState(state) = ServerEvent::read(&raw) else {
            panic!("a game state");
        };
        assert_eq!(state.moves.as_deref(), Some("e2e4"));
        assert_eq!(state.status, Some(Named::Other("someNewEnding".into())));
        assert_eq!(state.winner, None);
        assert!(!state.running());

        let start = json!({ "type": "gameStart", "game": { "gameId": "a", "color": "black",
            "status": { "name": "mate" } } });
        let ServerEvent::GameStart { game: Some(game) } = ServerEvent::read(&start) else {
            panic!("a game start");
        };
        assert_eq!(game.color, Some(Color::Black));
        let name = game.status.as_ref().and_then(|status| status.name.clone());
        assert_eq!(name, Some(Named::Known(GameStatus::Mate)));
        let text = serde_json::to_value(&game).unwrap();
        assert_eq!(
            (&text["color"], &text["winner"]),
            (&json!("black"), &json!(null))
        );
        for color in ["red", ""] {
            let start = json!({ "type": "gameStart", "game": { "gameId": "a", "color": color } });
            let ServerEvent::GameStart { game: Some(game) } = ServerEvent::read(&start) else {
                panic!("a game start");
            };
            assert_eq!(game.color, None);
        }
    }

    #[test]
    fn a_game_stream_names_its_game() {
        let state = ServerEvent::read(&json!({ "type": "gameState", "moves": "e2e4" }));
        let ServerEvent::GameState(state) = state.for_game("abc") else {
            panic!("a game state");
        };
        assert_eq!(state.id.as_deref(), Some("abc"));
        let start = ServerEvent::read(&json!({ "type": "gameStart", "game": { "gameId": "x" } }));
        assert_eq!(start.clone().for_game("abc"), start);
    }

    #[test]
    fn an_unknown_or_missing_type_is_other() {
        assert_eq!(
            ServerEvent::read(&json!({ "type": "challenge" })),
            ServerEvent::Other
        );
        assert_eq!(
            ServerEvent::read(&json!({ "moves": "e2e4" })),
            ServerEvent::Other
        );
        assert_eq!(ServerEvent::read(&json!("gameState")), ServerEvent::Other);
    }

    #[test]
    fn a_game_start_says_whether_the_board_can_play_it() {
        let start = |game| match ServerEvent::read(&json!({ "type": "gameStart", "game": game })) {
            ServerEvent::GameStart { game } => game.unwrap_or_default(),
            other => panic!("a game start: {other:?}"),
        };
        assert!(start(json!({ "gameId": "a" })).board_compatible());
        assert!(!start(json!({ "compat": { "board": false } })).board_compatible());
        assert!(start(json!({ "speed": "correspondence" })).correspondence());
    }

    /// A game of a list of games in progress reads as a game start names it; a game that is not
    /// an object reads as one with nothing said, playable on the board and not correspondence.
    #[test]
    fn a_listed_game_reads_as_a_game_start() {
        let game = GameRef::read(&json!({ "gameId": "a", "speed": "rapid", "compat": {} }));
        assert_eq!(game.game_id.as_deref(), Some("a"));
        assert!(game.board_compatible() && !game.correspondence());
        assert!(GameRef::read(&json!({ "speed": "correspondence" })).correspondence());
        assert_eq!(GameRef::read(&json!("a")), GameRef::default());
    }

    #[test]
    fn a_player_is_named_by_account_or_stockfish_level() {
        let player = |value| serde_json::from_value::<Player>(value).unwrap();
        assert_eq!(
            player(json!({ "name": "Bob", "aiLevel": 3 })).shown_name(),
            "Bob"
        );
        assert_eq!(
            player(json!({ "aiLevel": 3 })).shown_name(),
            "Stockfish level 3"
        );
        assert_eq!(player(json!({ "aiLevel": 0 })).shown_name(), "Opponent");
        assert_eq!(player(json!({})).shown_name(), "Opponent");
    }
}
