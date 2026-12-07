//! Serde building blocks for reading the store's JSON documents into typed records, each read
//! once rather than picked field by field from a `Value`.
//!
//! A plain `Option<T>` field (with `#[serde(default)]`) reads an absent key and null as None. A
//! field marked `#[serde(default, deserialize_with = "present")]` reads an absent key as None
//! and null as itself. A [`Loose`] field never fails: a value of another shape reads as None.
//! Unknown keys are ignored. Serde also reads a struct from an array, field by field, where
//! `value["key"]` found nothing: a record replacing such reads is read with [`object`].

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A value that reads as `T` when it has that shape, and as None otherwise (never an error).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Loose<T>(pub Option<T>);

impl<T> Default for Loose<T> {
    fn default() -> Self {
        Loose(None)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Loose<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Value::deserialize(deserializer).map(|value| Loose(T::deserialize(value).ok()))
    }
}

/// A JSON object read as `T`, and None for anything else, never an error (see [`object`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Object<T>(pub Option<T>);

impl<T> Default for Object<T> {
    fn default() -> Self {
        Object(None)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Value::deserialize(deserializer).map(|value| Object(into_object(value)))
    }
}

/// A key that is a list, or something else, which its reader refuses. Absent or null, it is
/// neither: read it as `Option<Listed<T>>`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Listed<T> {
    List(Vec<T>),
    Other,
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Listed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Array(items) => items
                .into_iter()
                .map(T::deserialize)
                .collect::<Result<Vec<T>, _>>()
                .map(Listed::List)
                .map_err(D::Error::custom),
            _ => Ok(Listed::Other),
        }
    }
}

/// `value` read as `T` when it is a JSON object: as `value["key"]` did, an array has no fields.
pub(crate) fn object<T: DeserializeOwned>(value: &Value) -> Option<T> {
    value
        .is_object()
        .then(|| T::deserialize(value).ok())
        .flatten()
}

/// [`object`], taking the value.
pub(crate) fn into_object<T: DeserializeOwned>(value: Value) -> Option<T> {
    value
        .is_object()
        .then(|| T::deserialize(value).ok())
        .flatten()
}

/// For an optional key that may be null: with `#[serde(default)]` an absent key is None, a
/// present one, null included, must read as `T`.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    struct Shape {
        loose: Loose<u8>,
        plain: Option<Value>,
        #[serde(deserialize_with = "present")]
        kept: Option<Value>,
        list: Option<Listed<Value>>,
    }

    #[test]
    fn keys_read_by_their_rules() {
        let shape = |value: Value| object::<Shape>(&value);
        assert_eq!(shape(json!({})), Some(Shape::default()));
        let read = shape(json!({ "loose": "7", "plain": null, "kept": null, "list": null }));
        assert_eq!(
            read,
            Some(Shape {
                kept: Some(Value::Null),
                ..Shape::default()
            })
        );
        let read = shape(json!({ "loose": 7, "plain": 1, "list": [1, "a"] })).unwrap();
        assert_eq!(read.loose, Loose(Some(7)));
        assert_eq!(read.plain, Some(json!(1)));
        assert_eq!(read.list, Some(Listed::List(vec![json!(1), json!("a")])));
        let read = shape(json!({ "list": { "a": 1 } })).unwrap();
        assert_eq!(read.list, Some(Listed::Other));
    }

    #[test]
    fn an_object_reads_only_from_an_object() {
        // Serde would read `[7]` as `{ "loose": 7 }`; `value["loose"]` found nothing in it.
        assert!(Shape::deserialize(&json!([7])).is_ok());
        for other in [json!([7]), json!(null), json!("a"), json!(1), json!(true)] {
            assert_eq!(object::<Shape>(&other), None, "{other}");
            assert_eq!(into_object::<Shape>(other.clone()), None, "{other}");
            let wrapped: Object<Shape> = serde_json::from_value(other.clone()).unwrap();
            assert_eq!(wrapped, Object(None), "{other}");
        }
    }
}
