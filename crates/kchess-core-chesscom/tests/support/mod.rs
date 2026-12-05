//! Helpers the Chess.com tests share.

use kchess_core_base::test_host::TestHost;

/// The tests' host: it keeps every log line and event.
pub type Recording = TestHost;

pub mod store {
    use kchess_contracts::CoreError;
    use kchess_contracts::check::check;
    use kchess_contracts::types::GamePageQuery;
    use kchess_core_store::store::{StoreContext, games};
    use serde_json::Value;

    /// A page of the game library as the facade answers `gamePage`, the query checked first.
    pub fn game_page(c: &StoreContext, query: &Value) -> Result<Value, CoreError> {
        let query = check::<GamePageQuery>(query.clone()).map_err(CoreError::new)?;
        Ok(serde_json::to_value(games::game_page(c, &query)?).expect("a page"))
    }
}
