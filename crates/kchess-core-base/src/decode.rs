//! Serde building blocks for reading JSON (Lichess's answers, the store's documents) into typed
//! records, each read once rather than picked field by field from a `Value`.
//!
//! A plain `Option<T>` field (with `#[serde(default)]`) reads an absent key and null as None. A
//! field marked `#[serde(default, deserialize_with = "present")]` reads an absent key as None,
//! and a present one as `T` (so null is refused, unless `T` reads null). A [`Loose`] field never
//! fails: a value of another shape reads as None. Unknown keys are ignored. Serde also reads a
//! struct from an array, field by field, where `value["key"]` found nothing: a record replacing
//! such reads is read with [`object`] or [`Object`].

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A value that reads as `T` when it has that shape, and as None otherwise (never an error).
#[derive(Clone, Debug, PartialEq)]
pub struct Loose<T>(pub Option<T>);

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

/// A JSON object read as `T`, and None for anything else, never an error. Serde would also read
/// a struct from an array, its fields in order, where indexing an array by key finds nothing:
/// a record that replaces `value["key"]` reads only an object, as that did.
#[derive(Clone, Debug, PartialEq)]
pub struct Object<T>(pub Option<T>);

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

/// `value` read as `T` when it is a JSON object (see [`Object`]).
pub fn object<T: DeserializeOwned>(value: &Value) -> Option<T> {
    value.is_object().then(|| read(value)).flatten()
}

/// [`object`], taking the value.
pub fn into_object<T: DeserializeOwned>(value: Value) -> Option<T> {
    value
        .is_object()
        .then(|| T::deserialize(value).ok())
        .flatten()
}

/// For an optional key: with `#[serde(default)]` an absent key is None, a present one must read
/// as `T`.
pub fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// `value` read as `T`, or None when it does not have that shape.
pub fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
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
        #[serde(deserialize_with = "present")]
        strict: Option<u8>,
    }

    #[test]
    fn keys_read_by_their_rules() {
        let shape = |value: Value| object::<Shape>(&value);
        assert_eq!(shape(json!({})), Some(Shape::default()));
        let read = shape(json!({ "loose": "7", "plain": null, "kept": null }));
        assert_eq!(
            read,
            Some(Shape {
                kept: Some(Value::Null),
                ..Shape::default()
            })
        );
        let read = shape(json!({ "loose": 7, "plain": 1, "strict": 2 })).unwrap();
        assert_eq!(read.loose, Loose(Some(7)));
        assert_eq!(read.plain, Some(json!(1)));
        assert_eq!(read.strict, Some(2));
        // Present, a strict key must read: null is not a number.
        assert_eq!(shape(json!({ "strict": null })), None);
        assert_eq!(shape(json!({ "strict": "2" })), None);
    }

    #[test]
    fn an_object_reads_only_from_an_object() {
        #[derive(Debug, Default, Deserialize, PartialEq)]
        #[serde(default)]
        struct Named {
            id: Loose<String>,
        }
        let named = |value| read::<Object<Named>>(&value).map(|named| named.0);
        assert_eq!(
            named(json!({ "id": "a" })),
            Some(Some(Named {
                id: Loose(Some("a".into()))
            }))
        );
        assert_eq!(named(json!({})), Some(Some(Named::default())));
        // Serde would read `["a"]` as `{ "id": "a" }`; `value["id"]` found nothing in it.
        assert!(read::<Named>(&json!(["a"])).is_some());
        for other in [json!(["a"]), json!(null), json!("a"), json!(1), json!(true)] {
            assert_eq!(named(other.clone()), Some(None), "{other}");
            assert_eq!(object::<Named>(&other), None, "{other}");
            assert_eq!(into_object::<Named>(other.clone()), None, "{other}");
        }
    }
}
