//! Stand-ins for the services KChess talks to, on 127.0.0.1: Lichess (`lichess`), which the app's
//! end-to-end tests and `cargo xtask bench` both point the core at through its test origin
//! (`KCHESS_TEST_LICHESS_BASE` under `KCHESS_STORE_DEBUG=1`), so the app is tested and measured
//! against the one Lichess.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`), but for
// the few steps a test takes through it, each allowed where it is.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "a stand-in Lichess answers as Lichess does, in JSON"
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod lichess;
