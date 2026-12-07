//! Serde building blocks for reading Lichess answers into typed shapes: bounded strings, keys
//! that may be absent but not null, and timestamps sent as JSON numbers.
//!
//! A plain `Option<T>` field (with `#[serde(default)]`) reads an absent key and null as None. A
//! field marked `#[serde(default, deserialize_with = "present")]` reads an absent key as None
//! but rejects null. A [`Loose`] field never fails: a value of another shape reads as None.
//! Unknown keys are ignored.

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A string of at most `MAX` UTF-16 code units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Text<const MAX: usize>(pub String);

impl<'de, const MAX: usize> Deserialize<'de> for Text<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.encode_utf16().count() > MAX {
            return Err(D::Error::custom(format!("longer than {MAX} characters")));
        }
        Ok(Text(text))
    }
}

impl<const MAX: usize> From<Text<MAX>> for String {
    fn from(text: Text<MAX>) -> String {
        text.0
    }
}

impl<const MAX: usize> std::ops::Deref for Text<MAX> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

/// A whole number of milliseconds read from any JSON number (the fraction is dropped).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Millis(pub i64);

impl<'de> Deserialize<'de> for Millis {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        f64::deserialize(deserializer).map(|ms| Millis(ms as i64))
    }
}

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
        Value::deserialize(deserializer).map(|value| Loose(read(&value)))
    }
}

/// A JSON object read as `T`, and None for anything else, never an error. Serde would also read
/// a struct from an array, its fields in order, where indexing an array by key finds nothing:
/// a record that replaces `value["key"]` reads only an object, as that did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Object<T>(pub Option<T>);

impl<T> Default for Object<T> {
    fn default() -> Self {
        Object(None)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Value::deserialize(deserializer).map(|value| Object(object(&value)))
    }
}

/// `value` read as `T` when it is a JSON object (see [`Object`]).
pub(crate) fn object<T: DeserializeOwned>(value: &Value) -> Option<T> {
    value.is_object().then(|| read(value)).flatten()
}

/// A list whose entries are read one by one: absent or of another shape, it is empty, and an
/// entry that does not read is skipped by [`each`].
pub(crate) type List<T> = Loose<Vec<Loose<T>>>;

/// The entries of `list` that read.
pub(crate) fn each<T>(list: &List<T>) -> impl Iterator<Item = &T> {
    list.0.iter().flatten().filter_map(|entry| entry.0.as_ref())
}

/// A JSON object as its entries, in the order Lichess sent them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entries<T>(pub Vec<(String, T)>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Entries(Vec::new())
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Entries<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        kchess_contracts::types::ordered_map::deserialize(deserializer).map(Entries)
    }
}

/// For an optional key that must not be null: with `#[serde(default)]` an absent key is None,
/// a present one must read as `T`.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// `value` read as `T`, or None when it does not have that shape.
pub(crate) fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Shape {
        name: Text<3>,
        #[serde(default, deserialize_with = "present")]
        strict: Option<u8>,
        #[serde(default)]
        loose: Option<u8>,
        #[serde(default)]
        any: Loose<u8>,
        at: Millis,
    }

    #[test]
    fn keys_read_by_their_rules() {
        let shape: Option<Shape> = read(&json!({ "name": "abc", "at": 1.9, "extra": true }));
        assert_eq!(
            shape,
            Some(Shape {
                name: Text("abc".into()),
                strict: None,
                loose: None,
                any: Loose(None),
                at: Millis(1),
            })
        );
        assert!(read::<Shape>(&json!({ "name": "abcd", "at": 0 })).is_none());
        // UTF-16 units: one astral character counts twice.
        assert!(read::<Shape>(&json!({ "name": "😀😀", "at": 0 })).is_none());
        assert!(read::<Shape>(&json!({ "name": "a", "at": 0, "strict": null })).is_none());
        assert!(read::<Shape>(&json!({ "name": "a", "at": 0, "loose": null })).is_some());
        assert!(read::<Shape>(&json!({ "name": "a" })).is_none());
        let any =
            |value| read::<Shape>(&json!({ "name": "a", "at": 0, "any": value })).map(|s| s.any);
        assert_eq!(any(json!(7)), Some(Loose(Some(7))));
        assert_eq!(any(json!("7")), Some(Loose(None)));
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
        for other in [json!(["a"]), json!(null), json!("a"), json!(1)] {
            assert_eq!(named(other.clone()), Some(None), "{other}");
            assert_eq!(object::<Named>(&other), None, "{other}");
        }
    }

    #[test]
    fn entries_keep_lichess_order() {
        let entries: Option<Entries<u8>> = read(&json!({ "z": 1, "a": 2, "m": 3 }));
        let keys: Vec<String> = entries.unwrap().0.into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["z", "a", "m"]);
        assert!(read::<Entries<u8>>(&json!([1, 2])).is_none());
    }
}
