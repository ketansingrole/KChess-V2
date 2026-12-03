//! A game's chat as lila keeps it: the players' room and the spectators' room, each line said
//! once, in order, keeping each room's last 150 lines. Lila's flood control drops a line its sender
//! repeats soon after, silently: the post still answers `ok`. A line said is heard on the game's streams open at that moment
//! (`chatLine`); one said after the game ended, its streams closed, is heard by no one.

use serde_json::{Value, json};
use tokio::time::{Duration, Instant};

/// How long flood control remembers a sender's line: the same text again within it is dropped.
const FLOOD: Duration = Duration::from_secs(10);

/// How many of a room's lines lila keeps, the latest (`ChatApi.persistLine`'s `$slice`).
pub const KEPT: usize = 150;

/// The players' room.
pub const PLAYER: &str = "player";
/// The spectators' room.
pub const SPECTATOR: &str = "spectator";

/// One line said in a game's chat.
#[derive(Clone, Debug)]
struct Said {
    room: &'static str,
    user: String,
    text: String,
    at: Instant,
}

/// A game's chat.
#[derive(Default)]
pub struct Chat {
    /// Whether the game's players and spectators talk while it is played.
    pub chatty: bool,
    lines: Vec<Said>,
    /// How many lines each room held when the game ended.
    ended: Option<(usize, usize)>,
    /// The lines flood control dropped: their sender, and the text.
    pub dropped: Vec<(String, String)>,
}

impl Chat {
    /// `user` says `text` in `room`: the `chatLine` the game's streams hear, or `None` when flood
    /// control dropped it as a repeat.
    pub fn say(&mut self, room: &'static str, user: &str, text: &str) -> Option<Value> {
        let now = Instant::now();
        let repeat = self
            .lines
            .iter()
            .rev()
            .take_while(|said| now - said.at < FLOOD)
            .any(|said| said.user == user && said.text == text);
        if repeat {
            self.dropped.push((user.to_string(), text.to_string()));
            return None;
        }
        self.lines.push(Said {
            room,
            user: user.to_string(),
            text: text.to_string(),
            at: now,
        });
        Some(json!({ "type": "chatLine", "room": room, "username": user, "text": text }))
    }

    /// The game ended: what each room holds now was said while it was played.
    pub fn end(&mut self) {
        if self.ended.is_none() {
            self.ended = Some((self.room(PLAYER).len(), self.room(SPECTATOR).len()));
        }
    }

    /// `room`'s lines in order, all of them, including those lila no longer keeps: who said
    /// each, and what.
    pub fn room(&self, room: &str) -> Vec<(String, String)> {
        self.lines
            .iter()
            .filter(|said| said.room == room)
            .map(|said| (said.user.clone(), said.text.clone()))
            .collect()
    }

    /// How many of `room`'s lines were said before the game ended; all of them while it is on.
    pub fn said_while_on(&self, room: &str) -> usize {
        match (self.ended, room) {
            (Some((players, _)), PLAYER) => players,
            (Some((_, spectators)), _) => spectators,
            (None, _) => self.room(room).len(),
        }
    }

    /// The players' chat as the Board API reads it (`GET /api/board/game/{id}/chat`).
    pub fn players_json(&self) -> Value {
        Value::Array(Self::lines_json(self.room(PLAYER)))
    }

    /// The spectators' chat as anyone reads it (`GET /api/game/{id}/chat`).
    pub fn spectators_json(&self) -> Value {
        json!({ "lines": Self::lines_json(self.room(SPECTATOR)) })
    }

    /// The lines lila keeps of a room, as JSON.
    fn lines_json(lines: Vec<(String, String)>) -> Vec<Value> {
        let start = lines.len().saturating_sub(KEPT);
        lines
            .into_iter()
            .skip(start)
            .map(|(user, text)| json!({ "user": user, "text": text }))
            .collect()
    }
}
