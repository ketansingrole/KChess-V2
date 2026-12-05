//! Helpers shared by the Lichess tests. `kchess-core`'s tests include the same files by `#[path]`
//! (its `tests/core/main.rs` and `tests/support/mod.rs`), so there is one copy, and a change to
//! one runs the tests of both crates.
// Each test binary uses part of what the two share.
#![allow(dead_code)]

mod waits;
// The wire recordings' check is the core crates' one, in the base's tests.
#[path = "../../../kchess-core-base/tests/support/wire.rs"]
pub mod wire;

pub use waits::{until, wait_until};
