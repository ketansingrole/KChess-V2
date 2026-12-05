//! The KChess core's store (`kchess.db` and the profile's documents), the endgame tablebases it
//! reads, and the network usage counters it keeps. Every other service of the core stands on it,
//! and it names none of them: a crate of its own, the compiler holds that.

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
    archive, capabilities, connection, disk, download, host, ids, loopback, net, power,
    profile_lock, record, secrets, sources, tasks, time,
};
#[allow(unused_imports)]
pub(crate) use kchess_core_base::{panics, process, zst};

pub mod store;
pub mod tablebase;
pub mod usage;
