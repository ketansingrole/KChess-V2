use crate::support;
use kchess_contracts::core_api::CoreApi;
use kchess_contracts::types::Assistance;
use kchess_core::{Config, Core};

#[tokio::test]
async fn the_engine_refuses_until_the_check_for_a_game_answers() {
    use kchess_contracts::check::Moves;
    use kchess_contracts::core_api::EngineApi;
    use kchess_contracts::types::EngineLevel;
    let dir = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = Core::open(Config::new(dir.path().to_path_buf()), host.clone()).unwrap();
    core.call("loadData", vec![]).await.unwrap();
    assert_eq!(core.assistance(), Assistance::Unverified);
    let refused = EngineApi::best_move(&core, Moves::default(), EngineLevel::Club, None)
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "Engine assistance is unavailable until your Lichess game status is verified."
    );
    core.close().await;
}
