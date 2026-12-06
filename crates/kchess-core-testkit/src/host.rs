//! The tests' host: it keeps every log line and event. The store's, the engines', the game
//! database's and `kchess-core`'s tests use it.

use std::sync::Arc;

use kchess_core_base::test_host::TestHost;

pub type Recording = TestHost;

pub fn host() -> Arc<Recording> {
    TestHost::new()
}
