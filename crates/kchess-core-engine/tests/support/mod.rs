//! Helpers shared by the engine tests: the scripted engine (`fake_uci.rs`, this package's
//! `kchess-engine-fake-uci`) and the engine services' surroundings, which live in
//! `kchess-core-testkit` (`engines`) with `kchess-core`'s tests, which share them.

pub use kchess_core_testkit::engines::*;

kchess_core_testkit::fake_engine!(env!("CARGO_BIN_EXE_kchess-engine-fake-uci"));

/// The wire recordings' check, on this crate's `tests/wire`.
pub mod wire {
    kchess_core_testkit::wire_recordings!();
}

/// The review queue's surroundings, its settings naming this package's scripted engine.
pub mod reviews {
    use kchess_core_engine::engine::review::ReviewSettings;
    pub use kchess_core_testkit::engines::reviews::*;

    /// Settings that name the fake engine as the configured engine.
    pub fn settings(auto: &str, on_battery: bool) -> ReviewSettings {
        settings_for(super::fake_path(), auto, on_battery)
    }
}
