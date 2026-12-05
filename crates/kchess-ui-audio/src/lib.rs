//! KChess's sounds and voice over GPUI: move and game sounds (`sound`), and moves said aloud
//! (`voice`) through the microphone (`microphone`). It depends on the design system (`kchess-ui`)
//! and the app's services (`kchess-ui-app`), never on the board, so it builds beside the board
//! rather than inside it: the board and the pages reach it as `kchess_ui_board::{sound, voice,
//! microphone}`.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod microphone;
pub mod sound;
pub mod voice;

use gpui_kit::{App, Global};
// The design system and the app's services, under the names these modules use.
use kchess_ui::{theme, widgets};
use kchess_ui_app::{core, log, settings, slow_calls};

/// Whether Space is the voice's while a board has the keys (held for push to talk): set by the
/// voice (`voice::init`), which the app owns. Until it is set, Space is the board's.
#[derive(Clone, Copy)]
pub struct SpaceTalks(pub fn(&App) -> bool);

impl Global for SpaceTalks {}

/// Whether Space is the voice's now.
pub fn space_talks(cx: &App) -> bool {
    cx.try_global::<SpaceTalks>()
        .is_some_and(|SpaceTalks(talks)| talks(cx))
}

/// The sound clips (`apps/gpui/assets/sounds`), embedded once.
#[derive(rust_embed::RustEmbed)]
#[folder = "../../apps/gpui/assets"]
#[include = "sounds/*.mp3"]
struct Sounds;

/// A sound clip by its file name in `sounds/`.
fn clip(name: &str) -> Option<std::borrow::Cow<'static, [u8]>> {
    Sounds::get(&format!("sounds/{name}")).map(|file| file.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Space is the board's until the app says the voice holds it, and then only while it does.
    #[gpui_kit::test]
    fn space_is_the_voices_only_while_the_app_says_so(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            assert!(!space_talks(cx));
            cx.set_global(SpaceTalks(|_| true));
            assert!(space_talks(cx));
            cx.set_global(SpaceTalks(|_| false));
            assert!(!space_talks(cx));
        });
    }

    /// The clips the sounds play are embedded.
    #[test]
    fn the_clips_are_embedded() {
        assert!(clip("Move.mp3").is_some());
    }
}
