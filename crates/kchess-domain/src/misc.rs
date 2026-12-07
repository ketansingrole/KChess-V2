//! Library documents, and the JavaScript-like values (`J`) the stored documents are read as.
//!
//! They stay in the domain because no one service owns them: the contracts' argument checks read
//! `patterns` and `constants`; the store, the core's library facade and the domain's own game
//! sessions decode stored sessions with `documents` and `value`; and the rules corpus pins them.

pub mod constants;
pub mod documents;
pub mod patterns;
pub(crate) mod unicode_tables;
pub mod value;

pub use constants::MAX_DOCUMENT;

use serde_json::Value;
use value::J;

impl From<&Value> for J {
    fn from(value: &Value) -> J {
        from_json(value)
    }
}

pub(crate) fn from_json(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Number(n) => J::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => J::Str(s.clone()),
        Value::Array(items) => J::Arr(items.iter().map(from_json).collect()),
        Value::Object(fields) => J::Obj(
            fields
                .iter()
                .map(|(k, v)| (k.clone(), from_json(v)))
                .collect(),
        ),
    }
}
