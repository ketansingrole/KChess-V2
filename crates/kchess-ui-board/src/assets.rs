//! What the board draws: its boards and piece sets (`apps/gpui/assets`, the app's assets folder),
//! embedded once. The app's asset source serves them with its own icons. The sounds are
//! `kchess-ui-audio`'s.

use std::borrow::Cow;

/// The boards and pieces.
#[derive(rust_embed::RustEmbed)]
#[folder = "../../apps/gpui/assets"]
#[include = "boards/*"]
#[include = "pieces/**/*.svg"]
struct Files;

/// A board image or piece, by its path (`boards/wood.jpg`).
pub fn shared(path: &str) -> Option<Cow<'static, [u8]>> {
    Files::get(path).map(|file| file.data)
}

/// Every embedded file's path.
pub fn paths() -> impl Iterator<Item = Cow<'static, str>> {
    Files::iter()
}

#[cfg(test)]
mod tests {
}
