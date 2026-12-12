use crate::theme::icon_size;
use gpui_kit::component::input::{Input, InputState};

use super::*;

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

pub fn search_input(state: &Entity<InputState>, label: impl Into<SharedString>) -> Input {
    Input::new(state)
        .prefix(icon("search").size(icon_size::SMALL))
        .cleanable(true)
        .aria_label(label.into())
}
