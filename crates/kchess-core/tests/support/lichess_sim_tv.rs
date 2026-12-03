//! A Lichess TV channel: it features one game at a time, each played to its end by others, then
//! the next. Its feed (`/api/tv/{channel}/feed`) sends the featured game (`featured`) on connect
//! and whenever the channel turns to the next, then each move (`fen`); it has no keep-alive, so
//! it is silent while a player thinks, sometimes for a minute. A gallery talks in each game's
//! spectators' room while it is on, and a little after it ends.

use serde_json::{Value, json};

use super::chat::Chat;

/// One featured game.
pub struct TvGame {
    pub id: String,
    /// The positions it goes through, the first before any move.
    pub positions: Vec<String>,
    pub moves: Vec<&'static str>,
    pub played: usize,
    pub chat: Chat,
}

impl TvGame {
    pub fn new(id: &str, positions: Vec<String>, moves: Vec<&'static str>) -> TvGame {
        TvGame {
            id: id.to_string(),
            positions,
            moves,
            played: 0,
            chat: Chat::default(),
        }
    }

    pub fn over(&self) -> bool {
        self.played == self.moves.len()
    }

    /// The position after the moves played, as the feed sends it: with its move number.
    fn fen(&self) -> String {
        format!(
            "{} - - 0 {}",
            self.positions[self.played],
            self.played / 2 + 1
        )
    }

    /// The feed's record of it featured.
    pub fn featured(&self) -> Value {
        json!({ "t": "featured", "d": {
            "id": self.id, "fen": self.fen(), "orientation": "white",
            "players": [
                { "color": "white", "seconds": 600, "user": { "name": "Dana" }, "rating": 2300 },
                { "color": "black", "seconds": 600, "user": { "name": "Eric" }, "rating": 2250 },
            ],
        } })
    }

    /// The feed's record of its last move.
    pub fn moved(&self) -> Value {
        json!({ "t": "fen", "d": {
            "fen": self.fen(), "lm": self.moves[self.played - 1], "wc": 500, "bc": 500,
        } })
    }
}

/// The channel.
pub struct Tv {
    pub channel: String,
    pub games: Vec<TvGame>,
    /// The game featured.
    pub at: usize,
    /// It showed all its games.
    pub done: bool,
}

impl Tv {
    pub fn featured(&self) -> &TvGame {
        &self.games[self.at]
    }

    pub fn game(&self, id: &str) -> Option<&TvGame> {
        self.games.iter().find(|game| game.id == id)
    }
}
