//! Serde building blocks for reading JSON (Lichess's answers, the store's documents, the library
//! documents the domain checks) into typed records, each read once rather than picked field by
//! field from a `Value`.
//!
//! They live here, the lowest crate that reads JSON, so that the domain's readers use them while
//! it stays pure (serde and serde_json alone); the core's crates take them through
//! `kchess_core_base::decode`, which re-exports this module.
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

/// Recorded inputs varied for the oracle tests that compare a record with the reader it
/// replaced: every key and item, at any depth, removed or given an odd value.
#[cfg(test)]
pub(crate) mod cases {
    use serde_json::{Value, json};

    /// Values of every JSON shape, and of the edges readers check (empty, signs, fractions,
    /// lengths, numbers as text).
    pub(crate) fn odd_values() -> Vec<Value> {
        vec![
            Value::Null,
            json!(true),
            json!(false),
            json!(0),
            json!(1),
            json!(2),
            json!(-1),
            json!(1.5),
            json!(1e300),
            json!(u64::MAX),
            json!(""),
            json!("1"),
            json!("x"),
            json!("white"),
            json!("x".repeat(300)),
            json!([]),
            json!([1]),
            json!(["x"]),
            json!({}),
            json!({ "a": 1 }),
        ]
    }

    /// `value` itself, then each key and item at every depth removed and replaced by each odd
    /// value, then the odd values themselves and `value` inside a list.
    pub(crate) fn variants(value: &Value) -> Vec<Value> {
        let mut cases = vec![value.clone()];
        vary(value, &mut |changed| cases.push(changed));
        cases.extend(odd_values());
        cases.push(json!([value.clone()]));
        cases
    }

    fn vary(value: &Value, out: &mut dyn FnMut(Value)) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    let mut removed = map.clone();
                    removed.shift_remove(key);
                    out(Value::Object(removed));
                    for odd in odd_values() {
                        let mut changed = map.clone();
                        changed.insert(key.clone(), odd);
                        out(Value::Object(changed));
                    }
                    vary(inner, &mut |inner| {
                        let mut changed = map.clone();
                        changed.insert(key.clone(), inner);
                        out(Value::Object(changed));
                    });
                }
            }
            Value::Array(items) => {
                for (index, inner) in items.iter().enumerate() {
                    let mut removed = items.clone();
                    removed.remove(index);
                    out(Value::Array(removed));
                    for odd in odd_values() {
                        let mut changed = items.clone();
                        changed[index] = odd;
                        out(Value::Array(changed));
                    }
                    vary(inner, &mut |inner| {
                        let mut changed = items.clone();
                        changed[index] = inner;
                        out(Value::Array(changed));
                    });
                }
            }
            _ => {}
        }
    }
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
