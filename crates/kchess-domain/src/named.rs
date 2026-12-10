//! A value Lichess names by a key: one KChess knows, or the key as Lichess sent it.
//!
//! Lichess adds speeds and perfs over time. A field typed as the enum alone would refuse a whole
//! answer over one new key, and a `#[serde(other)]` variant would lose the key a player is shown;
//! `Named` keeps it and writes it back unchanged.

use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

/// An enum whose every value has a wire key (every `union!` is one).
pub trait WireKey: Copy + 'static {
    /// The value `key` names; `None` for a key it does not know.
    fn from_key(key: &str) -> Option<Self>;
    /// Its wire key.
    fn as_str(self) -> &'static str;
}

/// A value of `T` Lichess names, or the key it sent when KChess does not know it. On the wire it
/// is the key alone, as `T` would be, so a known key reads and writes exactly as `T` does.
///
/// Build one from a key with `Named::from`: a key `T` knows is always `Known`, so two values
/// naming the same key are equal.
#[derive(Clone, Debug)]
pub enum Named<T> {
    Known(T),
    /// A key no value of `T` has, kept as Lichess sent it.
    Other(String),
}

impl<T: WireKey> Named<T> {
    /// The value, when KChess knows it.
    pub fn known(&self) -> Option<T> {
        match self {
            Named::Known(value) => Some(*value),
            Named::Other(_) => None,
        }
    }

    /// The key as on the wire.
    pub fn as_str(&self) -> &str {
        match self {
            Named::Known(value) => value.as_str(),
            Named::Other(key) => key,
        }
    }
}

/// The empty key: a field Lichess left out, read as the empty string it always was.
impl<T> Default for Named<T> {
    fn default() -> Self {
        Named::Other(String::new())
    }
}

impl<T: WireKey> From<T> for Named<T> {
    fn from(value: T) -> Self {
        Named::Known(value)
    }
}

impl<T: WireKey> From<&str> for Named<T> {
    fn from(key: &str) -> Self {
        T::from_key(key).map_or_else(|| Named::Other(key.to_string()), Named::Known)
    }
}

impl<T: WireKey> From<String> for Named<T> {
    fn from(key: String) -> Self {
        T::from_key(&key).map_or(Named::Other(key), Named::Known)
    }
}

/// Equal when they name the same key, however they were built.
impl<T: WireKey> PartialEq for Named<T> {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl<T: WireKey> Eq for Named<T> {}

impl<T: WireKey + PartialEq> PartialEq<T> for Named<T> {
    fn eq(&self, other: &T) -> bool {
        self.as_str() == other.as_str()
    }
}

impl<T: WireKey> std::hash::Hash for Named<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl<T: WireKey> fmt::Display for Named<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<T: WireKey> Serialize for Named<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de, T: WireKey> Deserialize<'de> for Named<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = Cow::<'de, str>::deserialize(deserializer)?;
        Ok(match key {
            Cow::Borrowed(key) => Named::from(key),
            Cow::Owned(key) => Named::from(key),
        })
    }
}

/// Its schema: one of `T`'s keys, or any other string.
impl<T: WireKey + schemars::JsonSchema> schemars::JsonSchema for Named<T> {
    fn schema_name() -> Cow<'static, str> {
        format!("Named_{}", T::schema_name()).into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "anyOf": [generator.subschema_for::<T>(), { "type": "string" }],
        })
    }
}

/// An optional `Named` written as its key, and absence as the empty string, for a field that
/// has always been a string empty while unknown (`#[serde(with = "…::empty_as_none")]`).
pub mod empty_as_none {
    use super::{Named, WireKey};
    use serde::{Deserialize, Serialize};

    pub fn serialize<T: WireKey, S: serde::Serializer>(
        value: &Option<Named<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .as_ref()
            .map_or("", Named::as_str)
            .serialize(serializer)
    }

    pub fn deserialize<'de, T: WireKey, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Named<T>>, D::Error> {
        let key = String::deserialize(deserializer)?;
        Ok((!key.is_empty()).then(|| Named::from(key)))
    }
}

pub fn key_or<'de, T: WireKey, D: serde::Deserializer<'de>>(
    sent: D,
    refused: crate::said::Said,
) -> Result<T, D::Error> {
    <String as serde::Deserialize>::deserialize(sent)
        .ok()
        .and_then(|key| T::from_key(&key))
        .ok_or_else(|| crate::said::refused(refused))
}

pub fn listed_key<'de, T: WireKey, D: serde::Deserializer<'de>>(
    sent: D,
    keys: &[&str],
) -> Result<T, D::Error> {
    let key = <String as serde::Deserialize>::deserialize(sent)?;
    T::from_key(&key).ok_or_else(|| {
        let expected = format!("one of {}", keys.join(", "));
        crate::said::refused(crate::said::check_invalid_value(expected))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::{Perf, Speed};

    /// A key KChess does not know is neither refused nor lost.
    #[test]
    fn an_unknown_key_round_trips() {
        for key in ["hyperBullet", "puzzle", "", "Blitz"] {
            let json = serde_json::to_string(key).unwrap();
            let speed: Named<Speed> = serde_json::from_str(&json).unwrap();
            assert_eq!(speed, Named::Other(key.to_string()));
            assert_eq!(speed.known(), None);
            assert_eq!(serde_json::to_string(&speed).unwrap(), json);
            let perf: Named<Perf> = serde_json::from_str(&json).unwrap();
            assert_eq!(perf.as_str(), key);
            assert_eq!(serde_json::to_string(&perf).unwrap(), json);
        }
        // Not a string is still refused, as a `String` field would refuse it.
        assert!(serde_json::from_str::<Named<Speed>>("3").is_err());
    }

    #[test]
    fn empty_is_absent() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Row {
            #[serde(with = "empty_as_none")]
            speed: Option<Named<Speed>>,
        }
        for (json, speed) in [
            (r#"{"speed":""}"#, None),
            (r#"{"speed":"rapid"}"#, Some(Named::Known(Speed::Rapid))),
            (r#"{"speed":"hyper"}"#, Some(Named::Other("hyper".into()))),
        ] {
            let row: Row = serde_json::from_str(json).unwrap();
            assert_eq!(row, Row { speed });
            assert_eq!(serde_json::to_string(&row).unwrap(), json);
        }
    }
}
