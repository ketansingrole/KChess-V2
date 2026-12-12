use std::sync::Arc;

use kchess_core_base::test_host::TestHost;

pub type Recording = TestHost;

pub fn host() -> Arc<Recording> {
    TestHost::new()
}
