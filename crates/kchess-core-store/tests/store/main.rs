//! The store's integration tests as one test binary, built against this crate alone: they ran in
//! `kchess-core`'s, so an edit here rebuilt the whole core before they could run. What starts a
//! `Core` stays in `kchess-core`'s tests.

#![allow(
    clippy::disallowed_types,
    reason = "the store keeps the profile as JSON; its tests write it so"
)]

#[path = "../support/mod.rs"]
mod support;

mod store_accounts;
mod store_games;
mod store_insights;
mod store_library_scale;
