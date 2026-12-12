use gpui_kit::{App, SharedString, Window};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

struct SettingNotice;

#[doc(hidden)]
pub const UNDO: &str = "undo-setting";

pub fn offer(
    title: impl Into<SharedString>,
    undo: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let note = Notice::new().title(title).id::<SettingNotice>();
    let note =
        kchess_ui::widgets::action_notification(note, UNDO, text::services::UNDO.as_str(), undo)
            .autohide(true);
    window.push_notice(note, cx);
}

pub fn switched(name: &str, on: bool) -> String {
    format!("{name} {}", if on { "on" } else { "off" })
}
