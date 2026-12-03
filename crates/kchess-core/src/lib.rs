//! The KChess headless core's services. Hosts drive it through `Core`.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub use kchess_contracts::USER_AGENT;

pub mod ai;
pub mod chesscom;
pub mod core;
pub mod downloads;
pub mod engine;
pub mod facade;
pub mod gamedb;
pub mod leftovers;
pub mod lichess;
pub mod puzzles;
pub mod store;
pub mod tablebase;
pub mod themes;
pub mod usage;
pub mod voice;

// What every area of the core stands on (`kchess-core-base`), under the names it always had.
#[doc(hidden)]
pub use kchess_core_base::test_host;
pub use kchess_core_base::{
    archive, capabilities, connection, disk, download, host, ids, loopback, net, power,
    profile_lock, record, secrets, sources, tasks, time,
};
pub(crate) use kchess_core_base::{panics, process, zst};

pub use crate::core::Core;
pub use host::{Config, Host, Level, TestSwitches, TestVoiceModel};
