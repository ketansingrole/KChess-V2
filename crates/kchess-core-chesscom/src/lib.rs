#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "Chess.com answers JSON, and the store keeps its games so; what the core answers is typed by `core_api!`"
)]

use kchess_hack as _;

pub mod chesscom;
