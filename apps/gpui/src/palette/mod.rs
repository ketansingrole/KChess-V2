//! The top bar's search box and command palette:
//! ⌘K searches pages and commands, `>` runs commands, `@` finds players, `#` changes settings,
//! `?` explains the prefixes. Results show under the box; ↑/↓ choose, Return runs, Esc closes.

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
pub(crate) use made::made;
#[cfg(test)]
pub(crate) use pages::page_command_keys;

#[cfg(test)]
use gpui_kit::App;

#[cfg(test)]
use command::Command;
#[cfg(test)]
use {
    actions::{app_commands, play_commands, player_commands},
    pages::{page_commands, places},
    settings::settings_commands,
};

/// Every command Quick Pick can offer now.
#[cfg(test)]
fn all_commands(cx: &App) -> Vec<Command> {
    [
        places(cx),
        page_commands(cx),
        play_commands(cx),
        app_commands(cx),
        settings_commands(cx),
        player_commands(cx),
    ]
    .concat()
}

/// Every command Quick Pick can offer now, by id and label.
#[cfg(test)]
pub(crate) fn command_ids(cx: &App) -> Vec<(String, String)> {
    all_commands(cx)
        .into_iter()
        .map(|command| (command.id.clone(), command.label.clone()))
        .collect()
}
