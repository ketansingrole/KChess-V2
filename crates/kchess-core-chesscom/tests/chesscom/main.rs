//! The Chess.com client's integration tests as one test binary, built against this crate alone:
//! they ran in `kchess-core`'s, so an edit here rebuilt the whole core before they could run.

#![allow(
    clippy::disallowed_types,
    reason = "Chess.com answers JSON; its tests write it so"
)]

// The scripted loopback server the other web clients' tests share (`kchess-core-testkit`).
use kchess_core_testkit::loopback_http as fixtures;
#[path = "../support/mod.rs"]
mod support;

mod chesscom_player;
mod chesscom_sync;
