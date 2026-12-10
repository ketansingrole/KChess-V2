//! KChess's app services over GPUI: what the pages read and write besides their views. The core
//! as the app holds it (`core`), the Lichess and Chess.com accounts (`accounts`), Settings (`settings`), view preferences (`prefs`) and the board's size among them (`board_size`), the games
//! played (`played`), reviews (`reviews`), timed runs (`runs`), the study library (`studies`), whether the computer is
//! online (`network`), the log (`log`), what a crash leaves in it (`crashes`), saving everything before quitting (`quit`), loading states
//! (`loading`), timers (`timer`), the writers that save to the core in order (`writer`) and the watch on calls that block the UI thread (`slow_calls`).
//! It never depends on the app, and never names the core's own crate: the app opens the core and
//! hands it over.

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

pub mod accounts;
pub mod background;
pub mod board_size;
pub mod core;
pub mod crashes;
pub mod interface_language;
#[cfg(any(test, feature = "test-support"))]
mod jitter;
pub mod lichess_engines;
pub mod live;
pub mod loading;
pub mod log;
pub mod network;
pub mod notifications;
pub mod played;
pub mod prefs;
pub mod quit;
pub mod reviews;
pub mod runs;
#[cfg(any(test, feature = "test-support"))]
// Test code, which other crates' tests build too: it records each call's arguments as the core's
// checks read them, JSON.
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_types)]
pub mod scripted;
pub mod setting_notice;
pub mod settings;
pub mod slow_calls;
pub mod studies;
pub mod timer;
pub(crate) mod writer;

/// What the tests of the crates the app is built from share (`test-support`), and a real core for
/// those that need one (`real-core`).
#[cfg(any(test, feature = "test-support"))]
// Test code, which other crates' tests build too.
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub mod tests;
