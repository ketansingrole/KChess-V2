use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::link::{Link, follow};
use crate::sections::Section;
use crate::widgets::{StatusBanner, Tone};
use kchess_ui::icon;

pub const TITLE: &str = "Stockfish isn't set up";

pub fn detail(to: &str) -> String {
    format!("Download it, or choose an engine you have, {to}.")
}

pub fn actions(id: &str, more: Option<AnyElement>) -> AnyElement {
    h_flex()
        .gap(kchess_ui::space::S)
        .flex_wrap()
        .children(buttons(id))
        .children(more)
        .into_any_element()
}

fn buttons(id: &str) -> [AnyElement; 2] {
    [
        Button::new(SharedString::from(format!("{id}-download")))
            .primary()
            .small()
            .icon(icon("download"))
            .label("Download Stockfish")
            .on_click(|_, window, cx| {
                crate::shell::open_settings(Section::Engine, window, cx);
                follow(Link::DownloadStockfish, window, cx);
            })
            .into_any_element(),
        Button::new(SharedString::from(format!("{id}-choose")))
            .outline()
            .small()
            .label("Choose engine…")
            .on_click(|_, window, cx| crate::shell::open_settings(Section::Engine, window, cx))
            .into_any_element(),
    ]
}

pub fn banner(id: &str, to: &str, more: Option<AnyElement>) -> StatusBanner {
    StatusBanner::new(Tone::Alert, icon("triangle-alert"), TITLE.into())
        .detail(detail(to).into())
        .extra(
            v_flex()
                .gap(kchess_ui::space::S_NUDGE)
                .items_end()
                .children(buttons(id))
                .children(more)
                .into_any_element(),
        )
}
