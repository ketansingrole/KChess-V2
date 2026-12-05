//! The KChess core's voice input: the offline speech model it downloads, checks and keeps in the
//! profile, and the speech helper (`kchess-voice`) it runs to recognize what is said. It stands on
//! the store; `kchess-core`'s facade answers the frontends' voice calls with it.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

// What it stands on, under the names it had in `kchess-core`.
#[cfg(test)]
use kchess_core_base::test_host;
use kchess_core_base::{archive, download, host, net, process, sources, tasks};
use kchess_core_store::usage;

pub mod voice;
