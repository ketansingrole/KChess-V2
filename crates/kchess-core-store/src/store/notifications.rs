//! The notification centre's history: the notifications KChess showed, newest first, as one
//! bounded, versioned document. It keeps at most `MAX_ENTRIES`, none older than `RETENTION`.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::documents::{DAMAGED_DOCUMENT, read_document, read_document_text, write_document};
use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{NotificationEntry, NotificationInput};

/// The document holding the history.
const HISTORY: &str = "notifications:history";
/// The document's shape: a later one is never written over by this release.
const VERSION: u32 = 1;
/// The most notifications kept.
pub(crate) const MAX_ENTRIES: usize = 100;
/// How long one is kept: 30 days, in milliseconds.
pub(crate) const RETENTION: f64 = 30. * 24. * 60. * 60. * 1000.;
const TOO_LARGE: kchess_contracts::said::Said =
    kchess_contracts::said::TOO_MANY_NOTIFICATIONS_ARE_KEPT;

#[derive(Serialize, Deserialize)]
struct History {
    version: u32,
    entries: Vec<NotificationEntry>,
}

/// The history as stored, or none when this release cannot read it in full (damaged, or from a
/// newer KChess), so a write never replaces it.
fn stored(host: &dyn Host, db: &Connection) -> Result<Option<Vec<NotificationEntry>>> {
    let Some(value) = read_document(host, db, HISTORY)? else {
        // Missing is empty; text that is not JSON is damaged.
        return Ok(read_document_text(db, HISTORY)?.is_none().then(Vec::new));
    };
    Ok(match serde_json::from_value::<History>(value) {
        Ok(history) => (history.version == VERSION).then_some(history.entries),
        Err(cause) => {
            host.log(
                Level::Warn,
                "notifications",
                &format!("The notification history is unreadable: {cause}"),
            );
            None
        }
    })
}

/// What is kept at `now`: newest first, the last 30 days, at most `MAX_ENTRIES`.
fn kept(mut entries: Vec<NotificationEntry>, now: f64) -> Vec<NotificationEntry> {
    entries.retain(|entry| entry.at >= now - RETENTION);
    entries.sort_by(|a, b| b.at.total_cmp(&a.at));
    entries.truncate(MAX_ENTRIES);
    entries
}

/// The notifications kept at `now`, newest first. Unreadable, there are none to show.
pub fn list(host: &dyn Host, db: &Connection, now: f64) -> Result<Vec<NotificationEntry>> {
    Ok(kept(stored(host, db)?.unwrap_or_default(), now))
}

/// Change the history with `change`, then keep what `now` keeps, and answer it.
fn change(
    host: &dyn Host,
    db: &Connection,
    now: f64,
    change: impl FnOnce(&mut Vec<NotificationEntry>),
) -> Result<Vec<NotificationEntry>> {
    let Some(mut entries) = stored(host, db)? else {
        return Err(CoreError::new(DAMAGED_DOCUMENT));
    };
    let before = entries.clone();
    change(&mut entries);
    let entries = kept(entries, now);
    if entries != before {
        let history = History {
            version: VERSION,
            entries: entries.clone(),
        };
        let value = serde_json::to_value(&history).map_err(|e| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_NOTIFICATIONS, e)
        })?;
        write_document(db, HISTORY, &value, &TOO_LARGE)?;
    }
    Ok(entries)
}

/// Keep `input`, arrived at `now`, as `id`. One with the key of a kept one replaces it, unless it
/// says the same, which leaves the kept one as it was (read or not).
pub fn record(
    host: &dyn Host,
    db: &Connection,
    input: NotificationInput,
    id: String,
    now: f64,
) -> Result<Vec<NotificationEntry>> {
    let input = input.into_inner();
    change(host, db, now, |entries| {
        if let Some(key) = &input.key
            && let Some(at) = entries.iter().position(|e| e.key.as_ref() == Some(key))
        {
            if entries[at].says(&input) {
                return;
            }
            entries.remove(at);
        }
        entries.insert(
            0,
            NotificationEntry {
                id,
                at: now,
                title: input.title,
                body: input.body,
                link: input.link,
                read: input.read,
                key: input.key,
            },
        );
    })
}

/// Mark `id` read, or every notification when `id` is none.
pub fn mark_read(
    host: &dyn Host,
    db: &Connection,
    id: Option<&str>,
    now: f64,
) -> Result<Vec<NotificationEntry>> {
    change(host, db, now, |entries| {
        for entry in entries.iter_mut() {
            if id.is_none_or(|id| entry.id == id) {
                entry.read = true;
            }
        }
    })
}

/// Remove `id`, or every notification when `id` is none.
pub fn clear(
    host: &dyn Host,
    db: &Connection,
    id: Option<&str>,
    now: f64,
) -> Result<Vec<NotificationEntry>> {
    change(host, db, now, |entries| {
        entries.retain(|entry| id.is_some_and(|id| entry.id != id))
    })
}

/// A history document written by hand, for the tests.
#[cfg(test)]
fn write_raw(db: &Connection, value: &serde_json::Value) {
    write_document(db, HISTORY, value, &TOO_LARGE).expect("written");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::in_memory;

    use serde_json::json;

    const NOW: f64 = 1_800_000_000_000.;

    fn input(title: &str) -> NotificationInput {
        NotificationInput::new(kchess_contracts::types::NotificationInputFields {
            title: title.into(),
            ..kchess_contracts::types::NotificationInputFields::default()
        })
        .expect("a notification")
    }

    #[test]
    fn a_history_from_a_newer_kchess_is_never_replaced() {
        in_memory(|ctx| {
            write_raw(ctx.db, &json!({ "version": 2, "entries": [] }));
            assert!(list(ctx.host, ctx.db, NOW).unwrap().is_empty());
            let refused = record(ctx.host, ctx.db, input("x"), "a".into(), NOW).unwrap_err();
            assert_eq!(refused.said, DAMAGED_DOCUMENT);
            assert!(clear(ctx.host, ctx.db, None, NOW).is_err());
        });
    }
}
