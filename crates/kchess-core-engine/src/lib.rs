//! The KChess core's engines: UCI processes and their deadlines, the shared engine scheduler,
//! analysis, game reviews and engine downloads. It stands on the store; what it needs of Lichess
//! (the engine host its registered engines use, the reviews Lichess has) the core hands it as a
//! trait or a closure (`external_engine::ExternalEngineHost`, `engine::bridge::FetchLichess`),
//! so it never builds the Lichess client.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

// What every area of the core stands on (`kchess-core-base`), under the names it always had.
#[doc(hidden)]
pub use kchess_core_base::test_host;
pub use kchess_core_base::{
    archive, capabilities, connection, disk, download, external_engine, host, ids, loopback, net,
    power, profile_lock, record, secrets, sources, tasks, time,
};
#[allow(unused_imports)]
pub(crate) use kchess_core_base::{panics, process, zst};

// The services it stands on, under the names they had in `kchess-core`.
pub use kchess_core_store::{store, tablebase, usage};

pub mod engine;
