#![allow(
    clippy::disallowed_types,
    reason = "Chess.com answers JSON; its tests write it so"
)]

use kchess_core_testkit::loopback_http as fixtures;
#[path = "../support/mod.rs"]
mod support;

mod chesscom_player;
mod chesscom_sync;
