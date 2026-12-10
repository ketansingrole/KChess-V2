//! The notice a settings change brings up, with Undo: a setting changed anywhere (Settings,
//! Quick Pick, a key, a page's own settings) can be tried and taken back without remembering
//! what it was. A newer change's notice replaces the one before.

use gpui_kit::{App, Window};

use crate::pages::settings::defaults;
use crate::settings::Edit;
use kchess_ui::text;

// The notice itself, which the pages show too (`crates/kchess-ui-app`).
pub(crate) use kchess_ui_app::setting_notice::{offer, switched};

/// Show the person's settings change `edit`, whose Undo takes it back.
pub(crate) fn edited(edit: &Edit, window: &mut Window, cx: &mut App) {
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
            .all(|change| defaults::is_default(change.key, &change.after));
        return if restored {
            text::app::DEFAULTS_RESTORED
        } else {
            text::app::SETTINGS_CHANGED
        }
        .into();
    };
    match defaults::name(change.key) {
        Some((name, true)) => switched(name, change.switched_on() == Some(true)),
        Some((name, false)) => text::app::changed(name),
        None => text::app::SETTING_CHANGED.into(),
    }
}
