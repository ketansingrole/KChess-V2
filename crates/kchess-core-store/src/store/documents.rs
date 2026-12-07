//! One bounded JSON document per key: raw text access, parsing, decoding, and the damaged-study
//! guard.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::decode::{Loose, object};
use super::json_codec::js_json;
use super::sql::Sql as _;
use crate::host::{Host, Level};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::Study;
use kchess_domain::js::utf16_len;
use kchess_domain::misc::MAX_DOCUMENT;

pub(crate) fn read_document_text(db: &Connection, key: &str) -> Result<Option<String>> {
    db.query_row(
        "SELECT body FROM documents WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .sql()
}

/// The parsed document; None when it is missing or not JSON.
pub(crate) fn read_document(host: &dyn Host, db: &Connection, key: &str) -> Result<Option<Value>> {
    let Some(body) = read_document_text(db, key)? else {
        return Ok(None);
    };
    match serde_json::from_str(&body) {
        Ok(value) => Ok(Some(value)),
        Err(cause) => {
            host.log(
                Level::Warn,
                "library",
                &format!("Stored document is not valid JSON: key={key} {cause}"),
            );
            Ok(None)
        }
    }
}

/// A document within its size limit, stored with its update time.
pub(crate) fn write_document(
    db: &Connection,
    key: &str,
    value: &Value,
    too_large: &str,
) -> Result<Value> {
    let body = js_json(value);
    if utf16_len(&body) > MAX_DOCUMENT {
        return Err(CoreError::new(too_large));
    }
    let now = now_ms();
    db.execute(
        "INSERT INTO documents (key, body, updatedAt) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET body = excluded.body, updatedAt = excluded.updatedAt",
        params![key, body, now],
    )
    .sql()?;
    Ok(Value::Null)
}

pub(crate) fn parse_text(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

pub(crate) fn decode_mistakes_text(text: &str) -> Option<Vec<kchess_domain::library::Drill>> {
    parse_text(text).and_then(|raw| kchess_domain::library::decode_mistakes(&raw))
}

pub(crate) fn decode_archived_game_text(text: &str) -> Option<kchess_domain::library::PlayedGame> {
    parse_text(text).and_then(|raw| kchess_domain::library::decode_archived_game(&raw))
}

/// A document this release cannot read in full is never replaced: a mutation would write what
/// it could read (often nothing) over it.
pub(crate) const DAMAGED_DOCUMENT: &str = "This saved data is damaged or from a newer KChess. It has been preserved; restore a backup or update KChess before changing it.";

/// A versioned document's `version`: None when it is not a number, or the document is not an
/// object.
pub(crate) fn version(raw: &Value) -> Option<f64> {
    #[derive(Deserialize)]
    struct Versioned {
        #[serde(default)]
        version: Loose<f64>,
    }
    object::<Versioned>(raw).and_then(|document| document.version.0)
}

/// A document of `items`, counted (never copied): None when they are not a list, or the
/// document is not an object.
pub(crate) fn item_count(raw: &Value) -> Option<usize> {
    #[derive(Deserialize)]
    struct Listing {
        items: Vec<IgnoredAny>,
    }
    object::<Listing>(raw).map(|document| document.items.len())
}

/// The stored document's `version` when it is newer than `known`.
fn newer_version(raw: &Value, known: u64) -> bool {
    version(raw).is_some_and(|version| version > known as f64)
}

/// Refuses a mutation of `key` when its stored text is not JSON, is of a newer version than this
/// release writes, or does not have the shape `readable` expects. A missing document is writable.
pub(crate) fn assert_replaceable(
    db: &Connection,
    key: &str,
    known_version: Option<u64>,
    readable: fn(&Value) -> bool,
) -> Result<()> {
    let Some(text) = read_document_text(db, key)? else {
        return Ok(());
    };
    let replaceable = parse_text(&text).is_some_and(|raw| {
        !known_version.is_some_and(|known| newer_version(&raw, known)) && readable(&raw)
    });
    if replaceable {
        Ok(())
    } else {
        Err(CoreError::new(DAMAGED_DOCUMENT))
    }
}

/// The study library could not be read, told apart by its kind, not its words.
pub(crate) fn damaged_studies() -> CoreError {
    CoreError::new(DAMAGED_STUDIES).with_kind(kchess_contracts::ErrorKind::Damaged)
}

pub(crate) const DAMAGED_STUDIES: &str = "The saved study library is damaged. Its data has been preserved; restore a backup before editing studies.";

/// Stored documents must not silently discard invalid or excess studies on the next mutation.
pub(crate) fn stored_studies(text: &str) -> Result<Vec<Study>> {
    if utf16_len(text) > MAX_DOCUMENT {
        return Err(damaged_studies());
    }
    let raw = parse_text(text).ok_or_else(damaged_studies)?;
    let decoded = kchess_domain::library::decode_studies(&raw).ok_or_else(damaged_studies)?;
    let raw_items = item_count(&raw).ok_or_else(damaged_studies)?;
    let mut ids = std::collections::HashSet::new();
    if decoded.len() != raw_items || decoded.iter().any(|study| !ids.insert(study.id.as_str())) {
        return Err(damaged_studies());
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Documents as this and earlier releases stored them, and shapes they never had.
    fn documents() -> Vec<Value> {
        let recorded = [
            // The studies before their table (version 2), and the marker after it (3).
            json!({ "version": 2, "items": [{ "id": "s", "name": "Study", "pgn": "1. e4 *",
                "updatedAt": 1, "chapters": [{ "id": "c", "name": "Chapter", "pgn": "1. e4 *" }] }] }),
            json!({ "version": 3 }),
            // The mistake drills, and a repertoire schedule.
            json!({ "version": 1, "items": [{ "id": "a", "fen": "8/8/8/8/8/8/8/8 w - - 0 1" }] }),
            json!({ "version": 1, "lines": { "study:white": { "e2e4": { "due": 0 } } } }),
        ];
        let odd = [
            json!(null),
            json!(true),
            json!(0),
            json!(1),
            json!(3),
            json!(3.0),
            json!(2.5),
            json!(-1),
            json!(u64::MAX),
            json!(1e300),
            json!("3"),
            json!(""),
            json!([]),
            json!([1, 2]),
            json!({}),
            json!({ "version": 3 }),
        ];
        let mut cases: Vec<Value> = odd.to_vec();
        for document in recorded {
            cases.push(json!([document.clone()]));
            for key in ["version", "items"] {
                let mut missing = document.clone();
                missing.as_object_mut().unwrap().remove(key);
                cases.push(missing);
                for value in &odd {
                    let mut changed = document.clone();
                    changed[key] = value.clone();
                    cases.push(changed);
                }
            }
            cases.push(document);
        }
        cases
    }

    /// The readers these replaced, which picked `version` and `items` from the JSON.
    fn version_by_value(raw: &Value) -> Option<f64> {
        raw.get("version").and_then(Value::as_f64)
    }

    fn items_by_value(raw: &Value) -> Option<usize> {
        raw.get("items").and_then(Value::as_array).map(Vec::len)
    }

    /// `migrate_studies`'s test of the marker, as it was.
    fn migrated_by_value(raw: &Value) -> bool {
        raw.get("version").is_some_and(|version| match version {
            Value::Number(n) => {
                n.as_u64() == Some(3) || n.as_i64() == Some(3) || n.as_f64() == Some(3.0)
            }
            _ => false,
        })
    }

    #[test]
    fn versions_and_items_read_as_before() {
        for raw in documents() {
            assert_eq!(
                version(&raw).map(f64::to_bits),
                version_by_value(&raw).map(f64::to_bits),
                "{raw}"
            );
            assert_eq!(item_count(&raw), items_by_value(&raw), "{raw}");
            assert_eq!(version(&raw) == Some(3.0), migrated_by_value(&raw), "{raw}");
            for known in [0, 1, 2, 3] {
                assert_eq!(
                    newer_version(&raw, known),
                    version_by_value(&raw).is_some_and(|version| version > known as f64),
                    "{raw} over {known}"
                );
            }
        }
    }
}
