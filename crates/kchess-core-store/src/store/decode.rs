use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

pub(crate) use kchess_core_base::decode::{Loose, Object, into_object, object, present};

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
