//! A game's result as PGN writes it: `1-0`, `0-1`, `1/2-1/2`, or `*` when there is none.
//!
//! Every result that crosses the core boundary or is stored in a document is this type, written
//! as its PGN string, so a field that was a string reads and writes exactly as before.

use std::fmt;

use shakmaty::Color;

use crate::records::games::Outcome;

crate::union!(
    /// A game's result, as the PGN `Result` tag and the end of its movetext write it; `*`
    /// (`Unknown`) when the game goes on, was abandoned, or its result is not known.
    GameResult {
        WhiteWins = "1-0",
        BlackWins = "0-1",
        Draw = "1/2-1/2",
        Unknown = "*",
    }
);

impl GameResult {
    /// A result as a PGN may write it: an en or em dash for the hyphen reads as the hyphen,
    /// anything else as `*`.
    pub fn parse(text: &str) -> GameResult {
        match text {
            "1-0" | "1–0" | "1—0" => GameResult::WhiteWins,
            "0-1" | "0–1" | "0—1" => GameResult::BlackWins,
            "1/2-1/2" | "1/2–1/2" | "1/2—1/2" => GameResult::Draw,
            _ => GameResult::Unknown,
        }
    }

    /// Whether the text is a result token of a PGN's movetext, `*` included.
    pub fn is_token(text: &str) -> bool {
        text == "*" || GameResult::parse(text) != GameResult::Unknown
    }

    /// The side that won; none for a draw or no result.
    pub fn winner(self) -> Option<Color> {
        match self {
            GameResult::WhiteWins => Some(Color::White),
            GameResult::BlackWins => Some(Color::Black),
            GameResult::Draw | GameResult::Unknown => None,
        }
    }

    /// The side `winner` names won: a win for it, else a draw.
    pub fn won_by(winner: Option<Color>) -> GameResult {
        match winner {
            Some(Color::White) => GameResult::WhiteWins,
            Some(Color::Black) => GameResult::BlackWins,
            None => GameResult::Draw,
        }
    }

    /// A side won or the game was drawn.
    pub fn is_decided(self) -> bool {
        self != GameResult::Unknown
    }

    /// The finished game's outcome; none for `*`.
    pub fn outcome(self) -> Option<Outcome> {
        match self {
            GameResult::WhiteWins => Some(Outcome::Wins(Color::White)),
            GameResult::BlackWins => Some(Outcome::Wins(Color::Black)),
            GameResult::Draw => Some(Outcome::Draw),
            GameResult::Unknown => None,
        }
    }
}

/// A finished game's result, or `*` while it goes on.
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

/// An optional result written as its string, and absence as the empty string, for a field that
/// has always been a string empty while no result is known (`#[serde(with = "…")]`).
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
    use serde_json::json;

    #[test]
    fn every_result_reads_and_writes_as_its_pgn_string() {
        for (result, text) in [
            (GameResult::WhiteWins, "1-0"),
            (GameResult::BlackWins, "0-1"),
            (GameResult::Draw, "1/2-1/2"),
            (GameResult::Unknown, "*"),
        ] {
            assert_eq!(serde_json::to_value(result).unwrap(), json!(text));
            assert_eq!(
                serde_json::from_value::<GameResult>(json!(text)).unwrap(),
                result
            );
            assert_eq!(result.as_str(), text);
            assert_eq!(result.to_string(), text);
            assert_eq!(GameResult::from_key(text), Some(result));
            assert_eq!(GameResult::parse(text), result);
        }
        assert_eq!(GameResult::ALL.len(), 4);
        for wrong in ["", "draw", "1/2", "½-½", " 1-0"] {
            assert!(
                serde_json::from_value::<GameResult>(json!(wrong)).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn its_schema_is_the_four_strings() {
        let schema = serde_json::to_value(schemars::schema_for!(GameResult)).unwrap();
        assert_eq!(schema["type"], "string");
        assert_eq!(schema["enum"], json!(["1-0", "0-1", "1/2-1/2", "*"]));
    }

    /// What the PGN reader accepted before the type: the dashes typesetting puts in a result,
    /// and nothing else (`½-½` and spaces included) read as a result.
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

    #[test]
    fn outcomes_and_winners_match_the_results() {
        for result in GameResult::ALL {
            assert_eq!(GameResult::from(result.outcome()), *result);
        }
        assert_eq!(GameResult::from(None), GameResult::Unknown);
        assert_eq!(GameResult::WhiteWins.winner(), Some(Color::White));
        assert_eq!(GameResult::BlackWins.winner(), Some(Color::Black));
        assert_eq!(GameResult::Draw.winner(), None);
        assert_eq!(GameResult::won_by(None), GameResult::Draw);
        assert!(!GameResult::Unknown.is_decided());
        assert!(GameResult::Draw.is_decided());
    }

    #[test]
    fn an_empty_string_is_no_result() {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct Field {
            #[serde(with = "empty_as_none")]
            result: Option<GameResult>,
        }
        for (value, text) in [(None, ""), (Some(GameResult::Draw), "1/2-1/2")] {
            let field = Field { result: value };
            assert_eq!(
                serde_json::to_value(&field).unwrap(),
                json!({ "result": text })
            );
            assert_eq!(
                serde_json::from_value::<Field>(json!({ "result": text })).unwrap(),
                field
            );
        }
    }
}
