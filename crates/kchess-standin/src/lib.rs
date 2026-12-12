#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "a stand-in Lichess answers as Lichess does, in JSON"
)]

use kchess_hack as _;

pub mod lichess;
