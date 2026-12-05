//! The Chess.com client's integration tests as one test binary, built against this crate alone:
//! they ran in `kchess-core`'s, so an edit here rebuilt the whole core before they could run.

#![allow(
    clippy::disallowed_types,
    reason = "Chess.com answers JSON; its tests write it so"
)]

#[path = "../../../kchess-core-base/tests/support/loopback_http.rs"]
#[allow(
    dead_code,
    reason = "the other web clients' tests use the rest: streams and request waits"
)]
mod fixtures;
#[path = "../support/mod.rs"]
mod support;

mod chesscom_player;
mod chesscom_sync;
