use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

pub trait WireKey: Copy + 'static {
    fn from_key(key: &str) -> Option<Self>;
    fn as_str(self) -> &'static str;
}

#[derive(Clone, Debug)]
pub enum Named<T> {
    Known(T),
    Other(String),
}

impl<T: WireKey> Named<T> {
    pub fn known(&self) -> Option<T> {
        match self {
            Named::Known(value) => Some(*value),
            Named::Other(_) => None,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Named::Known(value) => value.as_str(),
            Named::Other(key) => key,
        }
    }
}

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
    }

    #[test]
    fn a_key_that_is_not_a_string_is_refused_as_a_string_field_would_be() {
        assert!(serde_json::from_str::<Named<Speed>>("3").is_err());
        assert!(serde_json::from_str::<String>("3").is_err());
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
