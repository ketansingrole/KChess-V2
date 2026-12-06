//! The store's integration tests as one test binary, built against this crate alone: they ran in
//! `kchess-core`'s, so an edit here rebuilt the whole core before they could run. What starts a
//! `Core` stays in `kchess-core`'s tests.

#![allow(
    clippy::disallowed_types,
    reason = "the store keeps the profile as JSON; its tests write it so"
)]

/// Helpers shared by the store's tests: the profile, which `kchess-core`'s tests share
/// (`kchess-core-testkit`).
mod support {
    pub use kchess_core_testkit::store;
}

mod store_accounts;
mod store_games;
mod store_insights;
mod store_library_scale;
