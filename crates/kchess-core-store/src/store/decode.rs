//! The store's own serde building block for reading its JSON documents into typed records; the
//! ones it shares with the Lichess crate (`Loose`, `Object`, `present`, …) are
//! `kchess_core_base::decode`'s.

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

pub(crate) use kchess_core_base::decode::{Loose, Object, into_object, object, present};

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Default, Deserialize, PartialEq)]
    #[serde(default)]
    struct Shape {
        list: Option<Listed<Value>>,
    }

    #[test]
    fn a_list_or_something_else() {
        let list = |value: Value| object::<Shape>(&value).map(|shape| shape.list);
        assert_eq!(list(json!({})), Some(None));
        assert_eq!(list(json!({ "list": null })), Some(None));
        assert_eq!(
            list(json!({ "list": [1, "a"] })),
            Some(Some(Listed::List(vec![json!(1), json!("a")])))
        );
        for other in [json!({ "a": 1 }), json!("a"), json!(1), json!(true)] {
            assert_eq!(list(json!({ "list": other })), Some(Some(Listed::Other)));
        }
    }
}
