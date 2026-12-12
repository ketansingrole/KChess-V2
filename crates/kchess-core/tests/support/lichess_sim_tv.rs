use serde_json::{Value, json};

use super::chat::Chat;

pub struct TvGame {
    pub id: String,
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

    fn feed_fen(&self) -> String {
        format!(
            "{} - - 0 {}",
            self.positions[self.played],
            self.played / 2 + 1
        )
    }

    pub fn featured(&self) -> Value {
        json!({ "t": "featured", "d": {
            "id": self.id, "fen": self.feed_fen(), "orientation": "white",
            "players": [
                { "color": "white", "seconds": 600, "user": { "name": "Dana" }, "rating": 2300 },
                { "color": "black", "seconds": 600, "user": { "name": "Eric" }, "rating": 2250 },
            ],
        } })
    }

    pub fn moved(&self) -> Value {
        json!({ "t": "fen", "d": {
            "fen": self.feed_fen(), "lm": self.moves[self.played - 1], "wc": 500, "bc": 500,
        } })
    }
}

pub struct Tv {
    pub channel: String,
    pub games: Vec<TvGame>,
    pub at: usize,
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
