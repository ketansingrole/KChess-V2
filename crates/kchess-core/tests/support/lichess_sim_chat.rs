use serde_json::{Value, json};
use tokio::time::{Duration, Instant};

const FLOOD_WINDOW: Duration = Duration::from_secs(10);

pub const KEPT: usize = 150;

pub const PLAYER: &str = "player";
pub const SPECTATOR: &str = "spectator";

#[derive(Clone, Debug)]
struct Said {
    room: &'static str,
    user: String,
    text: String,
    at: Instant,
}

#[derive(Default)]
pub struct Chat {
    pub chatty: bool,
    lines: Vec<Said>,
    held_at_end: Option<(usize, usize)>,
    pub dropped: Vec<(String, String)>,
}

impl Chat {
    pub fn say(&mut self, room: &'static str, user: &str, text: &str) -> Option<Value> {
        let now = Instant::now();
        let repeat = self
            .lines
            .iter()
            .rev()
            .take_while(|said| now - said.at < FLOOD_WINDOW)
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

    pub fn end(&mut self) {
        if self.held_at_end.is_none() {
            self.held_at_end = Some((self.room(PLAYER).len(), self.room(SPECTATOR).len()));
        }
    }

    pub fn room(&self, room: &str) -> Vec<(String, String)> {
        self.lines
            .iter()
            .filter(|said| said.room == room)
            .map(|said| (said.user.clone(), said.text.clone()))
            .collect()
    }

    pub fn said_while_on(&self, room: &str) -> usize {
        match (self.held_at_end, room) {
            (Some((players, _)), PLAYER) => players,
            (Some((_, spectators)), _) => spectators,
            (None, _) => self.room(room).len(),
        }
    }

    pub fn players_json(&self) -> Value {
        Value::Array(Self::kept_lines_json(self.room(PLAYER)))
    }

    pub fn spectators_json(&self) -> Value {
        json!({ "lines": Self::kept_lines_json(self.room(SPECTATOR)) })
    }

    fn kept_lines_json(lines: Vec<(String, String)>) -> Vec<Value> {
        let start = lines.len().saturating_sub(KEPT);
        lines
            .into_iter()
            .skip(start)
            .map(|(user, text)| json!({ "user": user, "text": text }))
            .collect()
    }
}
