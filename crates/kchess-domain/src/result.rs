use std::fmt;

use shakmaty::Color;

use crate::records::games::Outcome;

crate::union!(
    GameResult {
        WhiteWins = "1-0",
        BlackWins = "0-1",
        Draw = "1/2-1/2",
        Unknown = "*",
    }
);

impl GameResult {
    pub fn parse(text: &str) -> GameResult {
        match text {
            "1-0" | "1–0" | "1—0" => GameResult::WhiteWins,
            "0-1" | "0–1" | "0—1" => GameResult::BlackWins,
            "1/2-1/2" | "1/2–1/2" | "1/2—1/2" => GameResult::Draw,
            _ => GameResult::Unknown,
        }
    }

    pub fn is_token(text: &str) -> bool {
        text == "*" || GameResult::parse(text) != GameResult::Unknown
    }

    pub fn winner(self) -> Option<Color> {
        match self {
            GameResult::WhiteWins => Some(Color::White),
            GameResult::BlackWins => Some(Color::Black),
            GameResult::Draw | GameResult::Unknown => None,
        }
    }

    pub fn won_by(winner: Option<Color>) -> GameResult {
        match winner {
            Some(Color::White) => GameResult::WhiteWins,
            Some(Color::Black) => GameResult::BlackWins,
            None => GameResult::Draw,
        }
    }

    pub fn is_decided(self) -> bool {
        self != GameResult::Unknown
    }

    pub fn outcome(self) -> Option<Outcome> {
        match self {
            GameResult::WhiteWins => Some(Outcome::Wins(Color::White)),
            GameResult::BlackWins => Some(Outcome::Wins(Color::Black)),
            GameResult::Draw => Some(Outcome::Draw),
            GameResult::Unknown => None,
        }
    }
}

impl From<Option<Outcome>> for GameResult {
    fn from(outcome: Option<Outcome>) -> Self {
        match outcome {
            None => GameResult::Unknown,
            Some(Outcome::Wins(winner)) => GameResult::won_by(Some(winner)),
            Some(Outcome::Draw) => GameResult::Draw,
        }
    }
}

impl fmt::Display for GameResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub mod empty_as_none {
    use super::GameResult;
    use serde::{Deserialize, Serialize};

    pub fn serialize<S: serde::Serializer>(
        value: &Option<GameResult>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.map_or("", GameResult::as_str).serialize(serializer)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<GameResult>, D::Error> {
        let key = String::deserialize(deserializer)?;
        if key.is_empty() {
            return Ok(None);
        }
        GameResult::from_key(&key)
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom(format!("not a game result: {key}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_what_a_pgn_writes() {
        for (text, result) in [
            ("1-0", GameResult::WhiteWins),
            ("1–0", GameResult::WhiteWins),
            ("1—0", GameResult::WhiteWins),
            ("0-1", GameResult::BlackWins),
            ("0–1", GameResult::BlackWins),
            ("0—1", GameResult::BlackWins),
            ("1/2-1/2", GameResult::Draw),
            ("1/2–1/2", GameResult::Draw),
            ("1/2—1/2", GameResult::Draw),
            ("*", GameResult::Unknown),
            ("draw", GameResult::Unknown),
            ("", GameResult::Unknown),
            ("½-½", GameResult::Unknown),
            (" 1-0", GameResult::Unknown),
        ] {
            assert_eq!(GameResult::parse(text), result, "{text}");
        }
        assert!(GameResult::is_token("*"));
        assert!(GameResult::is_token("1/2–1/2"));
        assert!(!GameResult::is_token("draw"));
    }
}
