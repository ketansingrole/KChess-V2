//! The board pages' own widgets: the player line above and below a board, the move list and the
//! board's setting rows; and, from `kchess_ui::widgets`, the generic widgets every page draws with.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::icon;
pub use kchess_ui::widgets::*;

use crate::theme::{Palette, radii, tint};

mod moves;
mod players;
mod reconnect;
mod setting_rows;
mod standings;
#[cfg(test)]
mod tests;

pub use moves::*;
pub use players::*;
pub use reconnect::*;
pub use setting_rows::*;
pub use standings::*;

/// A speed's name on its filter button (`toggle_button`): correspondence is shortened to fit
/// the row.
pub fn speed_label(speed: kchess_contracts::types::Speed) -> &'static str {
    use kchess_domain::perf::Speed;
    match Speed::from_key(speed.as_str()) {
        Some(Speed::Correspondence) => "Corr",
        Some(speed) => speed.label(),
        None => speed.as_str(),
    }
}

/// A connected account whose login lacks a permission a feature needs: what it would allow, and
/// Reconnect, which signs in again in the browser.
pub fn reconnect_banner(
    id: impl Into<ElementId>,
    detail: impl Into<SharedString>,
    cx: &App,
) -> StatusBanner {
    let busy = kchess_app::accounts::handle(cx).read(cx).busy;
    StatusBanner::new(
        Tone::Alert,
        icon("key-round"),
        "Lichess needs a new permission".into(),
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
                    .loading(busy)
                    .disabled(busy)
                    .on_click(|_, window, cx| {
                        kchess_app::accounts::handle(cx)
                            .update(cx, |accounts, cx| accounts.connect(window, cx))
                    }),
            )
            .into_any_element(),
    )
}

/// Connect Lichess, wherever a page needs an account: it signs in in the browser, and spins,
/// unavailable, while a sign-in runs.
pub fn connect_lichess(id: impl Into<ElementId>, cx: &App) -> Button {
    let busy = kchess_app::accounts::handle(cx).read(cx).busy;
    Button::new(id)
        .primary()
        .icon(icon("log-in"))
        .label("Connect Lichess")
        .loading(busy)
        .disabled(busy)
        .on_click(|_, window, cx| {
            kchess_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx))
        })
}
