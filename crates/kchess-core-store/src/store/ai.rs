//! The ChatGPT connection (tokens sealed by the credential store) with the model and effort every
//! AI feature uses, and the explanations already paid for.

use serde::Deserialize;
use serde_json::{Value, json};

use super::StoreContext;
use super::decode::{into_object, object};
use super::documents::{read_document, read_document_text, write_document};
use kchess_contracts::error::Result;

const CONNECTION: &str = "ai:connection";
const EXPLANATIONS: &str = "ai:explanations";
/// Explanations kept, oldest dropped first.
const MAX_EXPLANATIONS: usize = 200;

/// The stored connection's text, when there is one.
pub fn connection(ctx: &StoreContext) -> Result<Option<String>> {
    read_document_text(ctx.db, CONNECTION)
}

pub fn save_connection(ctx: &StoreContext, connection: &Value) -> Result<()> {
    write_document(
        ctx.db,
        CONNECTION,
        connection,
        "The ChatGPT connection is too large.",
    )
    .map(|_| ())
}

/// A stored explanation: its key and text, each of any shape, null when absent. The list keeps
/// each entry as it was written, one that is not an object included.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Explanation {
    key: Value,
    text: Value,
}

/// An entry's key: null when it has none, or is not an object.
fn key_of(entry: &Value) -> Value {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Keyed {
        key: Value,
    }
    object::<Keyed>(entry).unwrap_or_default().key
}

fn explanations(ctx: &StoreContext) -> Result<Vec<Value>> {
    Ok(match read_document(ctx.host, ctx.db, EXPLANATIONS)? {
        Some(Value::Array(list)) => list,
        _ => Vec::new(),
    })
}

pub fn explanation(ctx: &StoreContext, key: &str) -> Result<Value> {
    Ok(explanations(ctx)?
        .into_iter()
        .filter_map(into_object::<Explanation>)
        .find(|entry| entry.key == key)
        .map_or(Value::Null, |entry| entry.text))
}

pub fn save_explanation(ctx: &StoreContext, key: Value, text: Value) -> Result<()> {
    let mut list = explanations(ctx)?;
    list.retain(|entry| key_of(entry) != key);
    list.push(json!({ "key": key, "text": text }));
    let excess = list.len().saturating_sub(MAX_EXPLANATIONS);
    list.drain(..excess);
    write_document(
        ctx.db,
        EXPLANATIONS,
        &Value::Array(list),
        "Explanations are too large.",
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stored explanations as this release writes them, and entries of other shapes.
    fn stored() -> Vec<Value> {
        vec![
            json!({ "key": "e4 e5", "text": "The open game." }),
            json!({ "key": "d4", "text": { "summary": "Queen's pawn" } }),
            json!({ "key": 7, "text": "a number key" }),
            json!({ "key": null, "text": "a null key" }),
            json!({ "text": "no key" }),
            json!({ "key": "no text" }),
            json!({ "key": "d4", "text": "a second d4" }),
            json!(["d4", "an array"]),
            json!("d4"),
            json!(null),
        ]
    }

    /// The reader this replaced, which picked `key` and `text` from each entry.
    fn explanation_by_value(list: &[Value], key: &str) -> Value {
        list.iter()
            .find(|entry| entry["key"] == key)
            .map_or(Value::Null, |entry| entry["text"].clone())
    }

    /// Each key is found, and each saved over the entries it replaces, as before.
    #[test]
    fn explanations_read_and_replace_as_before() {
        let keys = [
            json!("e4 e5"),
            json!("d4"),
            json!("no text"),
            json!("absent"),
            json!(7),
            json!(null),
        ];
        crate::store::in_memory(|ctx| {
            let seed = || {
                write_document(ctx.db, EXPLANATIONS, &Value::Array(stored()), "").unwrap();
            };
            for key in &keys {
                seed();
                if let Some(text) = key.as_str() {
                    assert_eq!(
                        explanation(ctx, text).unwrap(),
                        explanation_by_value(&stored(), text),
                        "{key}"
                    );
                }
                save_explanation(ctx, key.clone(), json!("new")).unwrap();
                let mut expected: Vec<Value> = stored()
                    .into_iter()
                    .filter(|entry| entry["key"] != *key)
                    .collect();
                expected.push(json!({ "key": key, "text": "new" }));
                assert_eq!(explanations(ctx).unwrap(), expected, "{key}");
            }
        });
    }
}
