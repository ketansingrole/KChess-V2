//! The game database's integration tests as one test binary, built against this crate alone:
//! they ran in `kchess-core`'s, so an edit here rebuilt the whole core before they could run.
//! What starts a `Core` stays in `kchess-core`'s tests.

// The tests' host lives with the store's tests, which share it.
#[path = "../../../kchess-core-store/tests/support/host.rs"]
mod support;

mod gamedb_explore_scale;
mod gamedb_scale;
