use kchess_core_base::test_host::TestHost;

pub type Recording = TestHost;

pub mod store {
    use kchess_contracts::CoreError;
    use kchess_contracts::check::check;
    use kchess_contracts::types::GamePageQuery;
    use kchess_core_store::store::{StoreContext, games};
    use serde_json::Value;

    pub fn game_page(c: &StoreContext, query: &Value) -> Result<Value, CoreError> {
        let query = check::<GamePageQuery>(query.clone())
            .map_err(|cause| CoreError::new(kchess_contracts::said::Said::data(cause)))?;
        Ok(serde_json::to_value(games::game_page(c, &query)?).expect("a page"))
    }
}
