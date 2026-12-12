#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and keeps the profile as JSON; its tests write them so"
)]

use kchess_hack as _;

pub mod host;
pub mod waits;
pub mod wire;

#[cfg(feature = "engine")]
pub mod engines;
#[cfg(feature = "lichess")]
pub mod lichess_http;
#[cfg(feature = "store")]
pub mod store;
