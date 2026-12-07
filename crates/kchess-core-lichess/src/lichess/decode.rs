//! Serde building blocks for reading Lichess answers into typed shapes: bounded strings,
//! timestamps sent as JSON numbers, lists read entry by entry and objects kept in order. The
//! ones the store shares (`Loose`, `Object`, `present`, …) are `kchess_core_base::decode`'s.

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};

pub(crate) use kchess_core_base::decode::{Loose, Object, object, present, read};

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
    fn entries_keep_lichess_order() {
        let entries: Option<Entries<u8>> = read(&json!({ "z": 1, "a": 2, "m": 3 }));
        let keys: Vec<String> = entries.unwrap().0.into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["z", "a", "m"]);
        assert!(read::<Entries<u8>>(&json!([1, 2])).is_none());
    }
}
