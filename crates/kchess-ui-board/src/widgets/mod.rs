//! The board pages' own widgets: the player line above and below a board, the move list and the
//! board's setting rows; and, from `kchess_ui::widgets`, the generic widgets every page draws with.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::text;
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
    match speed {
        kchess_contracts::types::Speed::Correspondence => text::board::CORR.as_str(),
        speed => text::speed_named(speed.label()).as_str(),
    }
}

/// Connect Lichess, wherever a page needs an account: it signs in in the browser, and spins,
/// unavailable, while a sign-in runs.
pub fn connect_lichess(id: impl Into<ElementId>, cx: &App) -> Button {
    let busy = kchess_ui_app::accounts::handle(cx).read(cx).busy;
    Button::new(id)
        .primary()
        .icon(icon("log-in"))
        .label(text::CONNECT_LICHESS)
        .loading(busy)
        .disabled(busy)
        .on_click(|_, window, cx| {
            kchess_ui_app::accounts::handle(cx)
                .update(cx, |accounts, cx| accounts.connect(window, cx))
        })
}
