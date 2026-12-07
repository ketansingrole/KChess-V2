//! The position-lookup cache table. The cache keeps
//! the newest 256 entries. Decoding a cached entry and the explorer requests are
//! `crate::lichess::lookups`'s.

use rusqlite::{Connection, OptionalExtension, params, types::Value as Sql};
use serde::Deserialize;
use serde_json::Value;

use super::decode::object;
use super::library::js_json;
use super::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::js::utf16_len;

/// Stored entries beyond this size are not read back (`row.data.length > 512_000`).
const MAX_READ_LENGTH: usize = 512_000;
const MAX_ENTRIES: i64 = 256;

/// The stored JSON text of an entry, or null when it is missing or too large to read.
pub fn read(db: &Connection, key: &str) -> Result<Value> {
    let data: Option<String> = db
        .query_row(
            "SELECT data FROM position_lookups WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .sql()?;
    Ok(match data {
        Some(data) if utf16_len(&data) <= MAX_READ_LENGTH => Value::String(data),
        _ => Value::Null,
    })
}

/// The connected account the explorer request is signed with: the first by name, or null.
pub fn explorer_account(db: &Connection) -> Result<Value> {
    let username: Option<String> = db
        .query_row(
            "SELECT username FROM accounts WHERE connected = 1 ORDER BY username LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .sql()?;
    Ok(username.map_or(Value::Null, Value::String))
}

/// When a cached entry was fetched: any value, bound as a number or NULL (`sql::number`).
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Fetched {
    fetched_at: Option<Value>,
}

/// Store an entry as its JSON text, keyed by `key`, and keep only the newest entries. The entry
/// is the lookups' own document, stored whole.
pub fn write(db: &Connection, key: &str, value: &Value) -> Result<Value> {
    let fetched = object::<Fetched>(value).unwrap_or_default();
    let fetched_at = match super::sql::number(fetched.fetched_at.as_ref()) {
        // Missing or malformed timestamps sort first under `ORDER BY fetchedAt DESC`
        // (SQLite NULLs first on DESC) and would evict good rows first; coerce to 0.
        Sql::Null => Sql::Integer(0),
        number => number,
    };
    db.execute(
        "INSERT OR REPLACE INTO position_lookups (key, data, fetchedAt) VALUES (?1, ?2, ?3)",
        params![key, js_json(value), fetched_at],
    )
    .sql()?;
    db.execute(
        "DELETE FROM position_lookups WHERE key NOT IN (SELECT key FROM position_lookups ORDER BY fetchedAt DESC LIMIT ?1)",
        params![MAX_ENTRIES],
    )
    .sql()?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An entry's fetch time binds as the field-by-field reader bound it.
    #[test]
    fn fetch_times_bind_as_before() {
        let recorded = json!({ "fetchedAt": 1_700_000_000_000_i64, "value": { "moves": [] } });
        let mut cases = vec![recorded.clone(), json!([recorded.clone()]), json!(null)];
        for value in [
            json!(null),
            json!(2.5),
            json!(-1),
            json!(1e300),
            json!(u64::MAX),
            json!("1"),
            json!(true),
            json!([1]),
            json!({}),
        ] {
            let mut changed = recorded.clone();
            changed["fetchedAt"] = value;
            cases.push(changed);
        }
        let mut missing = recorded;
        missing.as_object_mut().unwrap().remove("fetchedAt");
        cases.push(missing);
        for case in &cases {
            let fetched = object::<Fetched>(case).unwrap_or_default();
            assert_eq!(
                super::super::sql::number(fetched.fetched_at.as_ref()),
                super::super::sql::number(case.get("fetchedAt")),
                "{case}"
            );
        }
    }
}
