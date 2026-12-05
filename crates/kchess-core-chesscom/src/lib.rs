//! The KChess core's Chess.com client: a player's public profile, their monthly archives and the
//! sync that keeps their games. It stands on the store; `kchess-core`'s facade answers the
//! frontends' Chess.com calls with it.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "Chess.com answers JSON, and the store keeps its games so; what the core answers is typed by `core_api!`"
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod chesscom;
