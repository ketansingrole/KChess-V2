pub use kchess_core_testkit::engines::*;

kchess_core_testkit::fake_engine!(env!("CARGO_BIN_EXE_kchess-engine-fake-uci"));

pub mod wire {
    kchess_core_testkit::wire_recordings!();
}

pub mod reviews {
    use kchess_core_engine::engine::review::ReviewSettings;
    pub use kchess_core_testkit::engines::reviews::*;

    pub fn settings(auto: &str, on_battery: bool) -> ReviewSettings {
        settings_for(super::fake_path(), auto, on_battery)
    }
}
