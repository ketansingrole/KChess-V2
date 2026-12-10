//! The app's lists and databases, over GPUI: the game databases (`game_db`), their list
//! (`game_db_list`) and the database or study a page saves games to (`database_target`), the
//! puzzle database (`puzzle_db`), the room a download needs on the disk (`room`), finding players
//! (`player_search`), the endgame tablebases' download (`tablebase_download`), a player's rating history (`rating_history`), Lichess activity by day
//! (`activity`) and a tournament's row (`event_rows`).
//! It depends on the design system (`kchess-ui`) and the app's services (`kchess-ui-app`), never on
//! the board, so it builds beside the board rather than inside it.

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
pub mod database_target;
pub mod event_rows;
pub mod game_db;
pub mod game_db_list;
pub mod player_search;
pub mod puzzle_db;
pub mod rating_history;
pub mod room;
pub mod tablebase_download;
#[cfg(test)]
mod test_app;

// The design system and the app's services, under the names these modules use.
use kchess_ui::{chart, dates, theme, widgets};
use kchess_ui_app::{core, loading, network, prefs};
