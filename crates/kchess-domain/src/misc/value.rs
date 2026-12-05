//! JavaScript values, as the library documents the TypeScript app stored are walked: the
//! documents' decoders (`documents.rs`) keep the rules that app read them by, `undefined`
//! properties and `typeof` included. The core's argument checks read JSON instead
//! (`kchess_contracts::check::decoder`).

/// Kept for the stored documents alone: profiles saved today were written by rules that read
/// `undefined` apart from `null` and lists as objects, and `documents.rs` still decodes them by
/// those rules. Nothing sent to the core is read as one.
///
/// A JSON-like value that also keeps what JSON cannot carry: `undefined` (a missing or
/// `undefined` property), NaN and the infinities (as `Num`), and binary data (a `Uint8Array`,
/// kept as its length and first bytes). Object properties keep their order.
#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Bytes { len: usize, head: Vec<u8> },
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    /// The property `key` of an object, present even when its value is `undefined`.
    pub(crate) fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }

    /// JavaScript truthiness (`!!value`).
    pub(crate) fn truthy(&self) -> bool {
        match self {
            J::Undef | J::Null => false,
            J::Bool(b) => *b,
            J::Num(n) => *n != 0.0 && !n.is_nan(),
            J::Str(s) => !s.is_empty(),
            J::Bytes { .. } | J::Arr(_) | J::Obj(_) => true,
        }
    }

    /// Whether `typeof value === 'object'` holds (`null` aside, which callers check first).
    pub(crate) fn is_object(&self) -> bool {
        matches!(self, J::Arr(_) | J::Obj(_) | J::Bytes { .. })
    }

    /// The JSON value a result is returned as. `undefined` properties are left out, as
    /// `JSON.stringify` does; anything JSON cannot carry becomes `null`.
    pub fn into_value(self) -> serde_json::Value {
        use serde_json::Value;
        match self {
            J::Undef | J::Null | J::Bytes { .. } => Value::Null,
            J::Bool(b) => Value::Bool(b),
            J::Num(n) => number_value(n),
            J::Str(s) => Value::String(s),
            J::Arr(items) => Value::Array(items.into_iter().map(J::into_value).collect()),
            J::Obj(fields) => Value::Object(
                fields
                    .into_iter()
                    .filter(|(_, v)| *v != J::Undef)
                    .map(|(k, v)| (k, v.into_value()))
                    .collect(),
            ),
        }
    }
}

/// A number as JSON. Integral numbers go out as integers, as `JSON.stringify` writes them, so a
/// consumer reading an integer (an id, a page) accepts the normalized value.
pub(crate) fn number_value(n: f64) -> serde_json::Value {
    use serde_json::Value;
    if n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// `#[serde(with = "whole")]`: a value written with its integral numbers as integers, as the
/// stored documents keep them (see [`integral`]); read as it is.
pub(crate) mod whole {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(crate) fn serialize<T: Serialize, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let value = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
        super::integral(value).serialize(serializer)
    }

    pub(crate) fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        T::deserialize(deserializer)
    }
}

/// Integral floating-point numbers of `value` as integers (see [`number_value`]).
pub fn integral(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Number(n) if n.is_f64() => n.as_f64().map_or(Value::Number(n), number_value),
        Value::Array(items) => Value::Array(items.into_iter().map(integral).collect()),
        Value::Object(fields) => {
            Value::Object(fields.into_iter().map(|(k, v)| (k, integral(v))).collect())
        }
        other => other,
    }
}

/// The own enumerable entries of a value, as `Object.keys`/spread see them: an object's fields, an
/// array's items by index, a `Uint8Array`'s bytes by index (the first four are kept, which is all a
/// key check can see), a string's code units by index.
pub(crate) fn own_entries(v: J) -> Vec<(String, J)> {
    match v {
        J::Obj(fields) => fields,
        J::Arr(items) => items
            .into_iter()
            .enumerate()
            .map(|(i, item)| (i.to_string(), item))
            .collect(),
        J::Bytes { len, head } => (0..len.min(4))
            .map(|i| {
                (
                    i.to_string(),
                    J::Num(f64::from(head.get(i).copied().unwrap_or(0))),
                )
            })
            .collect(),
        J::Str(s) => s
            .encode_utf16()
            .enumerate()
            .map(|(i, unit)| {
                // Unpaired surrogates cannot be held as Rust text; U+FFFD keeps the length.
                let c = char::from_u32(u32::from(unit)).unwrap_or('\u{FFFD}');
                (i.to_string(), J::Str(c.to_string()))
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integral_floats_become_integers() {
        assert_eq!(
            integral(serde_json::json!({ "a": [1.0, 0.5] })),
            serde_json::json!({ "a": [1, 0.5] })
        );
    }

    #[test]
    fn javascript_truthiness() {
        for falsy in [
            J::Undef,
            J::Null,
            J::Bool(false),
            J::Num(0.0),
            J::Num(-0.0),
            J::Num(f64::NAN),
            J::Str(String::new()),
        ] {
            assert!(!falsy.truthy(), "{falsy:?}");
        }
        for truthy in [
            J::Bool(true),
            J::Num(1.0),
            J::Num(-2.5),
            J::Num(f64::INFINITY),
            J::Str("0".into()),
            J::Arr(vec![]),
            J::Obj(vec![]),
        ] {
            assert!(truthy.truthy(), "{truthy:?}");
        }
    }

    /// Whole numbers become integers, but integers stay as they are, beyond a float's reach too.
    #[test]
    fn integral_leaves_integers_exact() {
        let big = serde_json::json!([9_007_199_254_740_993_i64, u64::MAX, 2.0, 2.5]);
        assert_eq!(
            integral(big),
            serde_json::json!([9_007_199_254_740_993_i64, u64::MAX, 2, 2.5])
        );
    }
}
