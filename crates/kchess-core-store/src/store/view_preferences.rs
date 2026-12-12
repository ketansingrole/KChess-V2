//! View preferences: how each page was last left (tabs, filters, sort orders, toggles), one JSON
//! value per `kchess:` name in one document. Kept here, every KChess app over the profile opens a
//! page as it was left.
//!
//! The document keeps every name it was given, so a preference this release does not know (one a
//! later release wrote) survives its writes; what it answers is the typed `ViewPreferences`, each
//! value read on its own, so an unreadable one reads as unset.

use serde_json::{Map, Value};

use super::StoreContext;
use super::documents::{read_document, write_document};
use super::json_codec::js_json;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{ViewPreference, ViewPreferences};
use kchess_domain::js::integral;
use kchess_domain::js::utf16_len;

/// The document holding every preference, as `{ key: value }`.
pub(crate) const VIEW_PREFERENCES: &str = "view:preferences";
/// One preference's largest JSON text: lists of recent items stay well below it.
const MAX_VALUE: usize = 16 * 1024;
/// The most keys kept; the app names fewer than a hundred.
const MAX_KEYS: usize = 500;

/// The document as stored, by name.
fn stored(ctx: &StoreContext) -> Result<Map<String, Value>> {
    Ok(match read_document(ctx.host, ctx.db, VIEW_PREFERENCES)? {
        Some(Value::Object(preferences)) => preferences,
        _ => Map::new(),
    })
}

/// Every preference this release reads.
pub fn all(ctx: &StoreContext) -> Result<ViewPreferences> {
    stored(ctx).map(|stored| ViewPreferences::from_stored(&stored))
}

/// Save one preference; a forget removes it, so the page's default applies again.
pub fn set(ctx: &StoreContext, preference: &ViewPreference) -> Result<()> {
    let (key, value) = preference.stored();
    // As the document keeps it, whole numbers as integers, so an unchanged value is seen as one.
    let value = value.map(integral);
    if let Some(value) = &value
        && utf16_len(&js_json(value)) > MAX_VALUE
    {
        return Err(CoreError::new(
            kchess_contracts::said::THIS_VIEW_PREFERENCE_IS_TOO_LARGE_TO,
        ));
    }
    let mut preferences = stored(ctx)?;
    match value {
        None => {
            if preferences.shift_remove(key).is_none() {
                return Ok(());
            }
        }
        Some(value) => {
            if preferences.get(key) == Some(&value) {
                return Ok(());
            }
            if !preferences.contains_key(key) && preferences.len() >= MAX_KEYS {
                return Err(CoreError::new(
                    kchess_contracts::said::TOO_MANY_VIEW_PREFERENCES_ARE_SAVED,
                ));
            }
            preferences.insert(key.to_string(), value);
        }
    }
    write_document(
        ctx.db,
        VIEW_PREFERENCES,
        &Value::Object(preferences),
        &kchess_contracts::said::TOO_MANY_VIEW_PREFERENCES_ARE_SAVED,
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::in_memory;
    use kchess_contracts::types::{ClockRotation, WatchTab};
    use serde_json::json;

    /// A profile's document as today's releases leave it reads by its types: one value that
    /// does not read is unset, and a name this release does not know is kept through its writes.
    #[test]
    fn a_kept_document_reads_by_type_and_keeps_names_it_does_not_know() {
        in_memory(|ctx| {
            let kept = json!({
                "kchess:watch-tab": "friends",
                "kchess:analysis-lines": 4,
                "kchess:interface-zoom": "auto",
                "kchess:knight-length": "long",
                "kchess:from-a-later-release": [1, 2],
            });
            write_document(
                ctx.db,
                VIEW_PREFERENCES,
                &kept,
                &kchess_contracts::said::Said::data("too many"),
            )
            .unwrap();
            let read = all(ctx).unwrap();
            assert_eq!(read.watch_tab, Some(WatchTab::Friends));
            assert_eq!(read.analysis_lines, Some(4));
            assert_eq!((read.interface_zoom, read.knight_length), (None, None));
            set(ctx, &ViewPreference::KnightLength(Some(60))).unwrap();
            let after = stored(ctx).unwrap();
            assert_eq!(after["kchess:from-a-later-release"], json!([1, 2]));
            assert_eq!(after["kchess:knight-length"], json!(60));
            assert_eq!(all(ctx).unwrap().knight_length, Some(60));
        });
    }

    /// The same value sent again leaves the document alone. A whole number in a float
    /// preference (a clock turned 180°) arrived as `180.0` while the document kept `180`, so it
    /// was written again and every other app re-read the preferences.
    #[test]
    fn an_unchanged_value_is_not_written_again() {
        in_memory(|ctx| {
            let turned = ViewPreference::ClockRotation(Some(ClockRotation {
                top: 180.,
                bottom: 0.,
            }));
            set(ctx, &turned).unwrap();
            let written = || -> i64 {
                ctx.db
                    .query_row(
                        "SELECT updatedAt FROM documents WHERE key = ?1",
                        [VIEW_PREFERENCES],
                        |row| row.get(0),
                    )
                    .unwrap()
            };
            ctx.db
                .execute(
                    "UPDATE documents SET updatedAt = 0 WHERE key = ?1",
                    [VIEW_PREFERENCES],
                )
                .unwrap();
            set(ctx, &turned).unwrap();
            set(ctx, &ViewPreference::BoardSize(Some(600.))).unwrap();
            assert_ne!(written(), 0, "a changed value is written");
            ctx.db
                .execute(
                    "UPDATE documents SET updatedAt = 0 WHERE key = ?1",
                    [VIEW_PREFERENCES],
                )
                .unwrap();
            set(ctx, &turned).unwrap();
            set(ctx, &ViewPreference::BoardSize(Some(600.))).unwrap();
            assert_eq!(written(), 0, "an unchanged value was written again");
        });
    }
}
