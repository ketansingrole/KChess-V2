//! The component gallery (`kchess_ui::gallery`) in a window of its own, from Quick Pick in a
//! development build.
use kchess_ui::text;

use gpui_kit::*;

pub(crate) fn open(_: &mut Window, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(760.), px(820.)), cx)),
        titlebar: Some(TitlebarOptions {
            title: Some(text::app::COMPONENT_GALLERY.text()),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    let opened = gpui_kit::open_window(options, cx, |_, cx| {
        cx.new(|_| kchess_ui::gallery::Gallery::new(kchess_ui::gallery::samples()))
    });
    crate::log_unless_open(opened, text::app::THE_GALLERY.as_str(), cx, |_| {});
}
