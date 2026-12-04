//! Lichess refused an account's login for something it needs a new permission for: the banner
//! that says so, with Reconnect.

use super::*;
use gpui_kit::component::WindowExt as _;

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
        SharedString::new_static("Lichess needs a new permission"),
    )
    .detail(detail.into())
    .extra(
        h_flex()
            .child(
                Button::new(id)
                    .small()
                    .outline()
                    .icon(icon("log-in"))
                    .label("Reconnect")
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
