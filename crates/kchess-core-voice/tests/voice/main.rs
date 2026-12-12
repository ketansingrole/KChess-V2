#![allow(
    clippy::disallowed_types,
    reason = "the helper answers JSON, and the recordings are compared as JSON"
)]

mod wire {
    kchess_core_testkit::wire_recordings!();
}

mod voice_model;
mod voice_recognizer;
