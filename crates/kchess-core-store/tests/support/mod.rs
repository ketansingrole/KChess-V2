//! Helpers shared by the store's tests. `kchess-core`'s tests include the same files by `#[path]`
//! (its `tests/support/mod.rs`), so there is one copy, and a change to one runs the tests of both
//! crates.
// Each test binary uses part of what they share.
#![allow(dead_code)]

mod host;
pub mod store;

#[allow(
    unused_imports,
    reason = "each test binary that includes this module uses part of it"
)]
pub use host::{Recording, host};
