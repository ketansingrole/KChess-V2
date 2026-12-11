//! Helpers shared by the integration tests.
#![allow(dead_code)]

use std::time::Duration;

// The engine helpers (with the tests' host, the waits and the review queue's surroundings) and
// the store's fixture live in `kchess-core-testkit`, which the engines' and the store's tests
// share.
pub use kchess_core_testkit::engines::*;
#[allow(
    unused_imports,
    reason = "each test binary that includes this module uses part of it"
)]
pub use kchess_core_testkit::store;

kchess_core_testkit::fake_engine!(env!("CARGO_BIN_EXE_kchess-fake-uci"));

/// The wire recordings' check, on this crate's `tests/wire`.
pub mod wire {
    kchess_core_testkit::wire_recordings!();
}

/// Saves `path` as the engine executable in the core's settings, as the settings page does.
pub fn save_engine_path(core: &kchess_core::Core, path: &str) {
    use kchess_core_store::store::games;
    let database = core.database_for_tests();
    let mut settings = database
        .read(|c| games::get_settings(c.db))
        .expect("settings")
        .into_inner();
    settings.core.engine_path = path.to_string();
    let settings = kchess_contracts::types::Settings::new(settings).expect("checked settings");
    database
        .write(|c| games::save_settings(c.db, &settings))
        .expect("save settings");
}

/// The first connection to `listener`, once the code under test has made it: the work that
/// connects has started. The stream is returned to keep it open.
pub async fn accepted(listener: &std::net::TcpListener) -> std::net::TcpStream {
    listener
        .set_nonblocking(true)
        .expect("a nonblocking listener");
    wait_until(Duration::from_secs(20), "a connection", || {
        listener.accept().ok().map(|(stream, _)| stream)
    })
    .await
}
