//! The notice a settings change brings up, with Undo: a setting changed anywhere (Settings,
//! Quick Pick, a key, a page's own settings) can be tried and taken back without remembering
//! what it was. A newer change's notice replaces the one before.

use gpui_kit::{App, Window};
use serde_json::Value;

use crate::pages::settings::defaults;
use crate::settings::Edit;

// The notice itself, which the pages show too (`crates/kchess-ui-app`).
pub use kchess_ui_app::setting_notice::{offer, switched};

/// Show the person's settings change `edit`, whose Undo takes it back.
pub fn edited(edit: &Edit, window: &mut Window, cx: &mut App) {
    let id = edit.id;
    offer(
        title(edit),
        move |_, cx| crate::settings::undo(cx, id),
        window,
        cx,
    );
}

/// "Premoves off", "Board theme changed"; "Defaults restored" or "Settings changed" for
/// several at once.
fn title(edit: &Edit) -> String {
    let [change] = edit.changes.as_slice() else {
        let restored = edit
            .changes
            .iter()
            .all(|change| defaults::is_default(&change.key, &change.after));
        return if restored {
            "Defaults restored"
        } else {
            "Settings changed"
        }
        .into();
    };
    match defaults::name(&change.key) {
        Some((name, true)) => switched(name, matches!(change.after, Value::Bool(true))),
        Some((name, false)) => format!("{name} changed"),
        None => "Setting changed".into(),
    }
}
