//! A serde [`Deserializer`] over an argument as sent, so the checks decode arguments into typed
//! structs. An error names the path of the value it rejected, for the checks that map it to their
//! own message.
//!
//! It reads JSON as the checks have always read it:
//! - `null` at the top is an argument not given (`undefined` in a message): an optional argument
//!   takes it as absent, nothing else accepts it. Inside a value, `null` is a value, which an
//!   optional field refuses as it refuses any other wrong type: a field not given is left out.
//! - A whole number is an integer however it was written (`7.0` as `7`), so integer fields accept
//!   a number a frontend wrote from a float; beyond 2^53 it is a float, which they refuse.
//! - A list read as a struct or a map is an object of its indices, never a struct by position.

use std::fmt;

use serde::de::{
    self, DeserializeOwned, DeserializeSeed, Deserializer, IntoDeserializer, MapAccess, SeqAccess,
    Unexpected, Visitor,
};
use serde_json::{Map, Value};

/// `value` as sent decoded as `T`; a `null` there is an argument not given.
pub(crate) fn decode<T: DeserializeOwned>(value: Value) -> Result<T, Error> {
    T::deserialize(Sent { value, top: true })
}

/// A property of a value as sent, taken out of it, decoded as `T`: `None` when the value has no
/// such property, which reads as an argument not given does; a `null` there is a value.
pub(crate) fn decode_property<T: DeserializeOwned>(value: Option<Value>) -> Result<T, Error> {
    match value {
        None => decode(Value::Null),
        Some(value) => T::deserialize(Sent::inner(value)),
    }
}

/// One step of the path to a rejected value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Key(String),
    Index(usize),
}

/// Why a value did not decode, and where. The path is empty when the value itself was rejected:
/// a missing or unknown property is reported at the object that lacks or has it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Error {
    pub path: Vec<Step>,
    pub message: String,
}

impl Error {
    /// The property names on the path, with `[]` for any list position.
    pub(crate) fn keys(&self) -> Vec<&str> {
        self.path
            .iter()
            .map(|step| match step {
                Step::Key(key) => key.as_str(),
                Step::Index(_) => "[]",
            })
            .collect()
    }

    fn at(mut self, step: Step) -> Error {
        self.path.insert(0, step);
        self
    }
}

impl fmt::Display for Error {
    /// `speeds[0]: unknown variant …`, or only the message for the value itself.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut path = String::new();
        for step in &self.path {
            match step {
                Step::Key(key) if path.is_empty() => path.push_str(key),
                Step::Key(key) => {
                    path.push('.');
                    path.push_str(key);
                }
                Step::Index(i) => path.push_str(&format!("[{i}]")),
            }
        }
        if path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{path}: {}", self.message)
        }
    }
}

impl std::error::Error for Error {}

impl de::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Error {
            path: Vec::new(),
            message: msg.to_string(),
        }
    }
}

/// The largest integer a float holds exactly (`Number.MAX_SAFE_INTEGER`).
const SAFE: f64 = 9_007_199_254_740_991.0;

/// A value as sent, and whether it is an argument itself (where `null` is one not given).
struct Sent {
    value: Value,
    top: bool,
}

impl Sent {
    fn inner(value: Value) -> Sent {
        Sent { value, top: false }
    }

    /// Whether it is an argument not given.
    fn absent(&self) -> bool {
        self.top && self.value.is_null()
    }

    fn unexpected(&self) -> Unexpected<'_> {
        match &self.value {
            Value::Null if self.top => Unexpected::Other("undefined"),
            Value::Null => Unexpected::Other("null"),
            Value::Bool(b) => Unexpected::Bool(*b),
            Value::Number(n) => Unexpected::Float(n.as_f64().unwrap_or_default()),
            Value::String(s) => Unexpected::Str(s),
            Value::Array(_) => Unexpected::Seq,
            Value::Object(_) => Unexpected::Map,
        }
    }

    fn fields(fields: Map<String, Value>) -> Fields {
        Fields {
            fields: fields.into_iter().collect::<Vec<_>>().into_iter(),
            pending: None,
        }
    }
}

impl<'de> Deserializer<'de> for Sent {
    type Error = Error;

    /// An argument not given and `null` have no Rust counterpart a field accepts: an optional
    /// argument takes the first as absent ([`Self::deserialize_option`]), and nothing takes the
    /// second. Whole numbers are integers, so integer fields accept them.
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Bool(b) => visitor.visit_bool(b),
            Value::Number(n) => {
                // As a float first, as a JavaScript number: an integer beyond 2^53 is not exact.
                let n = n.as_f64().unwrap_or(f64::NAN);
                if n.fract() == 0.0 && n.abs() <= SAFE {
                    if n >= 0.0 {
                        visitor.visit_u64(n as u64)
                    } else {
                        visitor.visit_i64(n as i64)
                    }
                } else {
                    visitor.visit_f64(n)
                }
            }
            Value::String(s) => visitor.visit_string(s),
            Value::Array(items) => {
                let mut seq = Items {
                    items: items.into_iter().enumerate(),
                };
                let value = visitor.visit_seq(&mut seq)?;
                match seq.items.len() {
                    0 => Ok(value),
                    left => Err(de::Error::invalid_length(left, &"fewer items")),
                }
            }
            Value::Object(fields) => visitor.visit_map(Sent::fields(fields)),
            Value::Null => Err(de::Error::invalid_type(self.unexpected(), &visitor)),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if self.absent() {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    /// Unit variants are named by a string.
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self.value {
            Value::String(s) => visitor.visit_enum(s.into_deserializer()),
            _ => Err(de::Error::invalid_type(self.unexpected(), &visitor)),
        }
    }

    /// An object or a list decodes as a struct or a map, by its own entries (a list by its
    /// indices, not by position), as `Object.keys` sees them.
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_map(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Object(fields) => visitor.visit_map(Sent::fields(fields)),
            Value::Array(items) => {
                let fields = items
                    .into_iter()
                    .enumerate()
                    .map(|(i, item)| (i.to_string(), item))
                    .collect::<Vec<_>>();
                visitor.visit_map(Fields {
                    fields: fields.into_iter(),
                    pending: None,
                })
            }
            _ => Err(de::Error::invalid_type(self.unexpected(), &visitor)),
        }
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct identifier
    }
}

/// A list's items, each error marked with its position.
struct Items {
    items: std::iter::Enumerate<std::vec::IntoIter<Value>>,
}

impl<'de> SeqAccess<'de> for &mut Items {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        match self.items.next() {
            Some((i, item)) => seed
                .deserialize(Sent::inner(item))
                .map(Some)
                .map_err(|e| e.at(Step::Index(i))),
            None => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.items.len())
    }
}

/// An object's properties, each error marked with its key.
struct Fields {
    fields: std::vec::IntoIter<(String, Value)>,
    pending: Option<(String, Value)>,
}

impl<'de> MapAccess<'de> for Fields {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        match self.fields.next() {
            Some((key, value)) => {
                let name = seed.deserialize(Sent::inner(Value::String(key.clone())))?;
                self.pending = Some((key, value));
                Ok(Some(name))
            }
            None => Ok(None),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let (key, value) = self
            .pending
            .take()
            .ok_or_else(|| <Error as de::Error>::custom("a value was read before its key"))?;
        seed.deserialize(Sent::inner(value))
            .map_err(|e| e.at(Step::Key(key)))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.fields.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Deserialize, Debug, PartialEq, schemars::JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Inner {
        n: u32,
        s: Option<String>,
    }

    #[derive(Deserialize, Debug, PartialEq, schemars::JsonSchema)]
    struct Outer {
        list: Vec<Inner>,
    }

    #[test]
    fn errors_name_the_path_of_the_rejected_value() {
        let bad = json!({ "list": [{ "n": 1 }, { "n": 1.5 }] });
        let error = decode::<Outer>(bad).unwrap_err();
        assert_eq!(error.keys(), ["list", "[]", "n"]);
        assert_eq!(
            error.to_string(),
            "list[1].n: invalid type: floating point `1.5`, expected u32"
        );
        let missing = json!({ "list": [{}] });
        let error = decode::<Outer>(missing).unwrap_err();
        assert_eq!(error.keys(), ["list", "[]"]);
        assert_eq!(error.to_string(), "list[0]: missing field `n`");
    }

    /// An argument not given is absent; `null` inside a value is refused like any wrong type,
    /// where serde_json would read it as `None`.
    #[test]
    fn absent_is_none_and_null_inside_is_refused() {
        assert_eq!(decode::<Option<u32>>(Value::Null).unwrap(), None);
        assert_eq!(
            decode::<u32>(Value::Null).unwrap_err().to_string(),
            "invalid type: undefined, expected u32"
        );
        let left_out = json!({ "n": 2 });
        assert_eq!(decode::<Inner>(left_out).unwrap(), Inner { n: 2, s: None });
        let null = json!({ "n": 2, "s": null });
        assert_eq!(
            decode::<Inner>(null).unwrap_err().to_string(),
            "s: invalid type: null, expected a string"
        );
        assert_eq!(
            decode::<Vec<Option<u32>>>(json!([null]))
                .unwrap_err()
                .to_string(),
            "[0]: invalid type: null, expected u32"
        );
    }

    /// A property taken out by hand reads as it does inside its object: `null` is a value.
    #[test]
    fn a_property_taken_out_is_null_where_null() {
        assert_eq!(decode_property::<Option<u32>>(None).unwrap(), None);
        assert_eq!(
            decode_property::<Option<u32>>(Some(Value::Null))
                .unwrap_err()
                .to_string(),
            "invalid type: null, expected u32"
        );
        assert_eq!(
            decode_property::<u32>(None).unwrap_err().to_string(),
            "invalid type: undefined, expected u32"
        );
    }

    /// A whole number written as a float is an integer; one beyond 2^53 is not exact, so not one.
    #[test]
    fn whole_numbers_are_integers_however_written() {
        assert_eq!(decode::<u32>(json!(7.0)).unwrap(), 7);
        assert_eq!(decode::<i32>(json!(-3.0)).unwrap(), -3);
        assert_eq!(
            decode::<u64>(json!(9_007_199_254_740_993_u64))
                .unwrap_err()
                .to_string(),
            "invalid type: floating point `9007199254740992.0`, expected u64"
        );
        assert_eq!(
            decode::<u32>(json!("7")).unwrap_err().to_string(),
            "invalid type: string \"7\", expected u32"
        );
    }

    /// A list is an object of its indices, never a struct by position.
    #[test]
    fn a_list_is_never_a_struct_by_position() {
        assert_eq!(
            decode::<Inner>(json!([2, null])).unwrap_err().to_string(),
            "unknown field `0`, expected `n` or `s`"
        );
        assert_eq!(
            decode::<Inner>(json!("text")).unwrap_err().to_string(),
            "invalid type: string \"text\", expected struct Inner"
        );
    }

    /// What a visitor is told about the size of the list or object it reads.
    struct Hint(Option<usize>);

    impl<'de> Deserialize<'de> for Hint {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Hint, D::Error> {
            struct Probe;
            impl<'de> Visitor<'de> for Probe {
                type Value = Hint;

                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a list or an object")
                }

                fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Hint, A::Error> {
                    let hint = seq.size_hint();
                    while seq.next_element::<de::IgnoredAny>()?.is_some() {}
                    Ok(Hint(hint))
                }

                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Hint, A::Error> {
                    let hint = map.size_hint();
                    while map
                        .next_entry::<de::IgnoredAny, de::IgnoredAny>()?
                        .is_some()
                    {}
                    Ok(Hint(hint))
                }
            }
            deserializer.deserialize_any(Probe)
        }
    }

    /// A list or an object says how many entries it holds, so what reads it can size itself.
    #[test]
    fn a_list_and_an_object_tell_their_size() {
        assert_eq!(decode::<Hint>(json!([1, 2, 3])).unwrap().0, Some(3));
        let object = json!({ "a": null, "b": null });
        assert_eq!(decode::<Hint>(object).unwrap().0, Some(2));
    }
}
