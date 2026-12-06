//! The notice a settings change brings up, with Undo: a setting changed anywhere (Settings,
//! Quick Pick, a key, a page's own settings) can be tried and taken back without remembering
//! what it was. A newer change's notice replaces the one before. Settings' own changes name
//! themselves in the app (`apps/gpui/src/setting_notice.rs`).

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, SharedString, Window};

/// The notices' id: one shows at a time.
struct SettingNotice;

/// The Undo button's element id.
#[doc(hidden)]
pub const UNDO: &str = "undo-setting";

/// Show that `title` changed, with Undo running `undo`.
pub fn offer(
    title: impl Into<SharedString>,
    undo: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let note = Notification::new().title(title).id::<SettingNotice>();
    let note = kchess_ui::widgets::action_notification(note, UNDO, "Undo", undo)
        // Unlike a deletion's, a setting's Undo goes as other notices do: the setting itself
        // stays where it can be changed back.
        .autohide(true);
    window.push_notification(note, cx);
}

/// "Premoves on", "Premoves off".
pub fn switched(name: &str, on: bool) -> String {
    format!("{name} {}", if on { "on" } else { "off" })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_switch_says_where_it_went() {
        assert_eq!(super::switched("Premoves", true), "Premoves on");
        assert_eq!(super::switched("Engine arrows", false), "Engine arrows off");
    }
}
