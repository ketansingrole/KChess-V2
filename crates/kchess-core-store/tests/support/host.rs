//! The tests' host: it keeps every log line and event. The engine's, the game database's and
//! `kchess-core`'s tests include this file by `#[path]`, so there is one copy.

use std::sync::Arc;

use kchess_core_store::test_host::TestHost;

pub type Recording = TestHost;

pub fn host() -> Arc<Recording> {
    TestHost::new()
}
