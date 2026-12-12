mod actions;
mod command;
mod made;
mod pages;
mod render;
mod settings;
mod view;

pub(crate) use render::kbd;
pub(crate) use view::{CommandPalette, PaletteHandle, init};

#[cfg(test)]
pub(crate) fn place_labels(cx: &gpui_kit::App) -> Vec<String> {
    pages::places(cx)
        .into_iter()
        .map(|command| command.label)
        .collect()
}
