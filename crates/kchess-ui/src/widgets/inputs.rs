//! Text fields with more than GPUI Kit's own: a search field, and a secret's field with a
//! full-size reveal button.

use crate::theme::icon_size;
use gpui_kit::component::input::{Input, InputState};

use super::*;

/// A field for a secret (an entry code), masked until its eye button shows it. GPUI Kit's own
/// `mask_toggle` draws that button 12 px square, too small a target, so this draws a small kit
/// button in the field instead. `state` starts masked (`InputState::masked(true)`).
pub fn secret_input(state: &Entity<InputState>, label: impl Into<SharedString>, cx: &App) -> Input {
    let label = label.into();
    let masked = state.read(cx).presentation().is_masked();
    let field = state.clone();
    Input::new(state).aria_label(label.clone()).suffix(
        Button::new("reveal")
            .ghost()
            // gpui-lints: allow(small_icon_button) it sits inside a field 32 px tall
            .small()
            .icon(icon(if masked { "eye" } else { "eye-off" }))
            .accessibility_label(if masked {
                text::show_secret(&label.to_lowercase())
            } else {
                text::hide_secret(&label.to_lowercase())
            })
            .tab_stop(false)
            .on_click(move |_, window, cx| {
                field.update(cx, |field, cx| field.toggle_masked(window, cx))
            }),
    )
}

/// A search field named `label`: a search icon before what is typed, and a button that clears it.
pub fn search_input(state: &Entity<InputState>, label: impl Into<SharedString>) -> Input {
    Input::new(state)
        .prefix(icon("search").size(icon_size::SMALL))
        .cleanable(true)
        .aria_label(label.into())
}
