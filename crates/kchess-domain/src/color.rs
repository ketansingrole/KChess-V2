//! A side of the board: shakmaty's `Color`, which the wire and stored documents write as
//! `"white"` or `"black"`.

pub use shakmaty::Color;

crate::union!(
    /// The side a player asks for: one, or either drawn at random.
    ColorChoice {
        White = "white",
        Black = "black",
        Random = "random",
    }
);

pub const fn name(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}

pub fn from_name(name: &str) -> Option<Color> {
    match name {
        "white" => Some(Color::White),
        "black" => Some(Color::Black),
        _ => None,
    }
}

crate::union!(
    /// A `Color` as the wire and a `by_name` field write it: `"white"` or `"black"`.
    ColorName {
        White = "white",
        Black = "black",
    }
);

impl From<ColorName> for Color {
    fn from(name: ColorName) -> Color {
        match name {
            ColorName::White => Color::White,
            ColorName::Black => Color::Black,
        }
    }
}

impl From<Color> for ColorName {
    fn from(color: Color) -> ColorName {
        match color {
            Color::White => ColorName::White,
            Color::Black => ColorName::Black,
        }
    }
}

/// `#[serde(with = "crate::color::by_name")]` for a `Color` field.
pub mod by_name {
    use serde::{Deserialize, Deserializer, Serializer, de};

    use super::Color;

    pub fn serialize<S: Serializer>(color: &Color, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(super::name(*color))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
        let name = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        super::from_name(&name)
            .ok_or_else(|| de::Error::unknown_variant(&name, &["white", "black"]))
    }
}

/// `#[serde(with = "crate::color::option_by_name")]` for an `Option<Color>` field.
pub mod option_by_name {
    use serde::{Deserialize, Deserializer, Serializer, de};

    use super::Color;

    pub fn serialize<S: Serializer>(
        color: &Option<Color>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match color {
            Some(color) => serializer.serialize_str(super::name(*color)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Color>, D::Error> {
        let Some(name) = <Option<std::borrow::Cow<'de, str>>>::deserialize(deserializer)? else {
            return Ok(None);
        };
        super::from_name(&name)
            .map(Some)
            .ok_or_else(|| de::Error::unknown_variant(&name, &["white", "black"]))
    }
}
