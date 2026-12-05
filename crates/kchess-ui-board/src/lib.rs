//! The board and the games on it, over GPUI: the board (`board`), opening a game on the analysis
//! board from any page (`analysis`), game sessions as views drive them (`game`), notation as
//! Settings shows it (`notation`), the boards and pieces embedded (`assets`), the board pages' own
//! widgets (`widgets`), the engine's evaluation as they show it (`engine_view`), pictures of a
//! game (`game_image`), the puzzle database (`puzzle_db`) and the game databases (`game_db`), the
//! ChatGPT explainer (`ai`), a player's rating history (`rating_history`), the puzzle board
//! (`puzzle_board`), exporting games (`export`), finding players (`player_search`), a
//! tournament's row (`event_rows`) and Lichess activity by day (`activity`). Move and game sounds
//! (`sound`) and moves said aloud (`voice`) through the microphone (`microphone`) are
//! `kchess-ui-audio`'s, under the names the pages use here.
//! It depends on the design system (`kchess-ui`), the app's services (`kchess-ui-app`) and the
//! sounds and voice (`kchess-ui-audio`), never on the app.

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

pub mod activity;
pub mod ai;
pub mod analysis;
pub mod assets;
pub mod board;
pub mod broadcast_push;
pub mod database_target;
pub mod engine_view;
pub mod event_rows;
pub mod export;
pub mod game;
pub mod game_db;
pub mod game_db_list;
pub mod game_image;
pub mod game_rows;
pub mod live_game;
pub mod notation;
pub mod player_search;
pub mod position_engine;
pub mod puzzle_board;
pub mod puzzle_db;
pub mod rating_history;
pub mod room;
#[cfg(any(test, feature = "test-support"))]
// Test code, which other crates' tests build too.
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub mod testing;
pub mod widgets;

// The sounds and voice, under the board's names for them.
use kchess_ui_audio::space_talks;
pub use kchess_ui_audio::{SpaceTalks, microphone, sound, voice};

use gpui_kit::App;
// The design system and the app's services, under the names the app's modules use.
use kchess_ui::keys::keys;
use kchess_ui::{chart, dates, theme};
use kchess_ui_app::{accounts, core, loading, log, network, played, prefs, quit, settings};

pub use actions::*;

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(kchess, [ToggleZen, FlipBoard]);
}

/// "Flip board", with the key that turns the board.
pub fn flip_label(cx: &App) -> String {
    match keys(&FlipBoard, cx) {
        Some(key) => format!("Flip board ({key})"),
        None => "Flip board".into(),
    }
}
