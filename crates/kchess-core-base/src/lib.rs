//! What the KChess core's services stand on: its task scope and clocks, the network and its
//! downloads, the host it reports to, its connections, archives, processes and secrets. Apart from
//! the core (`kchess-core`) so that its areas can build on it as crates of their own, and an edit
//! to one area does not rebuild what every area shares.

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

pub mod archive;
pub mod cache;
pub mod capabilities;
pub mod connection;
pub mod connectivity;
pub mod decode;
pub mod disk;
pub mod download;
pub mod external_engine;
pub mod host;
pub mod ids;
pub mod loopback;
pub mod meter;
pub mod net;
pub mod panics;
pub mod power;
pub mod process;
pub mod profile_lock;
pub mod record;
pub mod retry;
pub mod secrets;
#[cfg(test)]
mod source_scan;
pub use kchess_upstream::sources;
pub mod tasks;
// The core's crates' own tests use it (`crate::test_host` in their unit tests, and their
// integration tests), each turning on `test-support` in its `[dev-dependencies]`: shipped builds
// leave it out.
#[cfg(any(test, feature = "test-support"))]
pub mod test_host;
pub mod time;
pub mod zst;
