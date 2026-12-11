use std::fmt;

use serde::de::{DeserializeOwned, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

pub const AS_SENT: &str = "kchess_domain::decode::AsSent";

struct AsSent;

impl<'de> Visitor<'de> for AsSent {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a value")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(self, sent: D) -> Result<Value, D::Error> {
        Value::deserialize(sent)
    }
}

pub fn as_sent<'de, D: Deserializer<'de>>(sent: D) -> Result<Value, D::Error> {
    sent.deserialize_newtype_struct(AS_SENT, AsSent)
}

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

pub fn object<T: DeserializeOwned>(value: &Value) -> Option<T> {
    value.is_object().then(|| read(value)).flatten()
}

pub fn into_object<T: DeserializeOwned>(value: Value) -> Option<T> {
    value
        .is_object()
        .then(|| T::deserialize(value).ok())
        .flatten()
}

pub fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

pub fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

#[cfg(test)]
pub(crate) mod cases {
    use serde_json::{Value, json};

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
