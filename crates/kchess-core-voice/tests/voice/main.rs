//! The voice model's and the speech recognizer's integration tests as one test binary, built
//! against this crate alone: they ran in `kchess-core`'s, so an edit here rebuilt the whole core
//! before they could run. What starts a `Core` stays in `kchess-core`'s tests.

#![allow(
    clippy::disallowed_types,
    reason = "the helper answers JSON, and the recordings are compared as JSON"
)]

#[path = "../../../kchess-core-base/tests/support/wire.rs"]
#[allow(
    dead_code,
    reason = "the other core crates' tests use the rest: the steadied comparison"
)]
mod wire;

mod voice_model;
mod voice_recognizer;
