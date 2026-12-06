//! The voice model's and the speech recognizer's integration tests as one test binary, built
//! against this crate alone: they ran in `kchess-core`'s, so an edit here rebuilt the whole core
//! before they could run. What starts a `Core` stays in `kchess-core`'s tests.

#![allow(
    clippy::disallowed_types,
    reason = "the helper answers JSON, and the recordings are compared as JSON"
)]

/// The wire recordings' check, on this crate's `tests/wire` (`kchess-core-testkit`).
mod wire {
    kchess_core_testkit::wire_recordings!();
}

mod voice_model;
mod voice_recognizer;
