//! What the core crates' integration tests share, so there is one copy of each helper and a
//! change to one runs the tests of every crate using it. Only ever a dev-dependency
//! (`members::Role::TestSupport`, held by xtask's `dependencies`): nothing shipped builds it.
//!
//! Each crate's tests turn on the part they use (`Cargo.toml`'s features), so none builds a
//! service over it: the loopback server, the wire recordings' check, the tests' host and waits
//! always; the store's profile (`store`), the Lichess fixtures (`lichess`) and the engine
//! services' surroundings (`engine`) when asked.
//!
//! A crate's integration tests link the crate under test as an ordinary library, the same one
//! this crate builds on, so a type from here (a `kchess_core_store::store::Database`) is the type
//! the tests name.

// A test helper fails the test that called it, with `expect`, as test code does: this crate is
// not held to the shipped crates' `deny(clippy::unwrap_used, clippy::expect_used)` (`check`).
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and keeps the profile as JSON; its tests write them so"
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod host;
pub mod loopback_http;
pub mod waits;
pub mod wire;

#[cfg(feature = "engine")]
pub mod engines;
#[cfg(feature = "lichess")]
pub mod lichess_http;
#[cfg(feature = "store")]
pub mod store;
