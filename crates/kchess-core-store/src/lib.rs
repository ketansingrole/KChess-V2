//! The KChess core's store (`kchess.db` and the profile's documents), the endgame tablebases it
//! reads, and the network usage counters it keeps. Every other service of the core stands on it,
//! and it names none of them: a crate of its own, the compiler holds that.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

// What every area of the core stands on (`kchess-core-base`), under the names it always had.
#[cfg(test)]
use kchess_core_base::test_host;
pub(crate) use kchess_core_base::{connection, download, host, ids, net, tasks, time};

pub mod store;
pub mod tablebase;
pub mod usage;
