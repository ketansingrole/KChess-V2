//! Pure readers of what Lichess and Chess.com send, each called by one of the core's service
//! crates: Lichess's stream events and failed responses (`lichess`, for `kchess-core-lichess`)
//! and a Chess.com archive game (`chesscom`, for `kchess-core-chesscom`).
//!
//! They are not chess rules, so they are not the domain's; they are a crate of their own rather
//! than their services' because they do no I/O: `fuzz/` runs them, and the domain's rules corpus
//! pins the Lichess readers (`tests/rules_corpus.rs`), without the core's network stack, store and
//! keyring.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the readers read what the sites send as JSON"
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod chesscom;
pub mod lichess;
