use gpui_kit::{App, Window};

use crate::pages::settings::defaults;
use crate::settings::Edit;
use kchess_ui::text;

pub(crate) use kchess_ui_app::setting_notice::{offer, switched};

pub(crate) fn edited(edit: &Edit, window: &mut Window, cx: &mut App) {
    let id = edit.id;
    offer(
        title(edit),
        move |_, cx| crate::settings::undo(cx, id),
        window,
        cx,
    );
}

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
