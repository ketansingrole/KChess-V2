//! The KChess core's Lichess client: accounts and their tokens, play, streams, studies,
//! tournaments, teams and the rest of what the core asks of Lichess. It stands on the store.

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
pub(crate) use kchess_core_base::{
    capabilities, connection, host, ids, loopback, net, sources, tasks, time,
};

// The services it stands on, under the names they had in `kchess-core`.
pub(crate) use kchess_core_store::{store, usage};

pub mod lichess;
