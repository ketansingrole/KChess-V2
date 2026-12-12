//! Lichess refused an account's login for something it needs a new permission for: the banner
//! that says so, with Reconnect.

use super::*;
use gpui_kit::component::WindowExt as _;
use kchess_ui::text;

/// "Lichess needs a new permission", `detail` saying what connecting @account again allows, and
/// Reconnect (`id`), which connects an account. In a dialog (`in_dialog`), Reconnect closes it
/// first.
pub fn reconnect_banner(
    id: impl Into<ElementId>,
    detail: impl Into<SharedString>,
    in_dialog: bool,
) -> StatusBanner {
    StatusBanner::new(
        Tone::Alert,
        icon("key-round"),
        text::board::LICHESS_NEEDS_A_NEW_PERMISSION.text(),
    )
    .detail(detail.into())
    .extra(
        h_flex()
            .child(
                Button::new(id)
                    .small()
                    .outline()
                    .icon(icon("log-in"))
                    .label(text::board::RECONNECT)
                    .on_click(move |_, window, cx| {
                        if in_dialog {
                            window.close_dialog(cx);
                        }
                        crate::accounts::handle(cx)
                            .update(cx, |accounts, cx| accounts.connect(window, cx));
                    }),
            )
            .into_any_element(),
    )
}

/// Asks to connect a Lichess account for something that needs one: `title`, why, and `ok`
/// beside `cancel`; `ok` connects an account.
pub fn ask_connect(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    buttons: (impl Into<SharedString>, &'static str),
) {
    confirm(
        window,
        cx,
        gpui_kit::component::button::ButtonVariant::Primary,
        title,
        description,
        buttons,
        |window, cx| {
            crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx));
        },
    );
}
