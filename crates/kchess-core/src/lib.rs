//! The KChess headless core's services. Hosts drive it through `Core`.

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

pub(crate) use kchess_contracts::USER_AGENT;

pub(crate) mod ai;
pub mod chesscom;
pub(crate) mod core;
pub(crate) mod downloads;
pub(crate) mod facade;
pub(crate) mod leftovers;
pub mod puzzles;
pub(crate) mod themes;
pub mod voice;

// What every area of the core stands on (`kchess-core-base`), under the names it always had.
#[doc(hidden)]
pub use kchess_core_base::test_host;
pub(crate) use kchess_core_base::{
    archive, capabilities, disk, download, ids, panics, process, secrets, sources, zst,
};
pub use kchess_core_base::{
    connection, host, loopback, net, power, profile_lock, record, tasks, time,
};

// The services in crates of their own, under the names they always had here.
pub use kchess_core_engine::engine;
pub use kchess_core_gamedb::gamedb;
pub use kchess_core_lichess::lichess;
pub use kchess_core_store::{store, tablebase, usage};

pub use crate::core::Core;
pub use host::{Config, Host, Level, TestSwitches, TestVoiceModel};
