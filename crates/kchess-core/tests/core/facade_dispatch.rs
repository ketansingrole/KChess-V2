use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;
use serde_json::{Value, json};

async fn settle_the_live_game_check(core: &Core) {
    core.call("resumeOnline", vec![]).await.expect("no game");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn review_get_takes_an_optional_variant() {
    let dir = tempfile::tempdir().expect("profile");
    let core = Core::open(Config::new(dir.path().to_path_buf()), TestHost::quiet()).expect("opens");
    settle_the_live_game_check(&core).await;
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let zh = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
    let moves = json!(["e2e4", "d7d5", "e4d5", "d8d5"]);
    for args in [
        vec![json!(start), moves.clone()],
        vec![json!(start), moves.clone(), Value::Null],
        vec![
            json!(zh),
            json!(["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"]),
            json!("crazyhouse"),
        ],
    ] {
        let found = core.call("reviewGet", args.clone()).await;
        assert_eq!(
            found.map_err(|cause| cause.message),
            Ok(Value::Null),
            "{args:?}"
        );
    }
    let drop_in_a_standard_game = core
        .call("reviewGet", vec![json!(start), json!(["P@e3"])])
        .await;
    assert!(drop_in_a_standard_game.is_err());
    core.close().await;
}
