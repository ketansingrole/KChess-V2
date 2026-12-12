use crate::support;

use std::path::Path;
use std::sync::Arc;

use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;

const CLOSED_ANSWER: &str = "The KChess core is closed.";

fn open(dir: &Path, host: &Arc<TestHost>) -> Arc<Core> {
    Arc::new(Core::open(Config::new(dir.to_path_buf()), host.clone()).expect("the profile opens"))
}

#[tokio::test]
async fn closing_twice_is_harmless_and_frees_the_profile() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    let refused = Core::open(Config::new(dir.path().to_path_buf()), host.clone());
    assert!(refused.is_err(), "a live profile is not shared");
    core.close().await;
    core.close().await;
    let reopened = Core::open(Config::new(dir.path().to_path_buf()), host.clone());
    assert!(reopened.is_ok(), "a closed profile reopens");
}

#[tokio::test]
async fn closing_leaves_the_write_ahead_logs_for_the_next_open() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    core.call("loadData", vec![]).await.expect("opened");
    core.call("puzzleDbStatus", vec![])
        .await
        .expect("puzzles opened");
    support::save_engine_path(&core, "/kept/engine");
    core.close().await;
    for name in ["kchess.db-wal", "puzzles.db-wal"] {
        let size = std::fs::metadata(dir.path().join(name)).map_or(0, |meta| meta.len());
        assert!(
            size > 0,
            "{name} was checkpointed away when the core closed"
        );
    }
    let reopened = open(dir.path(), &host);
    let settings = reopened
        .database_for_tests()
        .read(|c| kchess_core_store::store::games::get_settings(c.db))
        .expect("settings");
    assert_eq!(settings.core.engine_path, "/kept/engine");
    reopened.close().await;
}

#[tokio::test]
async fn a_closed_core_refuses_later_calls_and_reopens_nothing() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    core.call("loadData", vec![]).await.expect("opened");
    core.close().await;
    let db = dir.path().join("kchess.db");
    std::fs::remove_file(&db).expect("database removed");
    let later = core
        .call("loadData", vec![])
        .await
        .expect_err("a closed core refuses");
    assert_eq!(later.message, CLOSED_ANSWER);
    assert!(!core.analysis_running_for_tests());
    assert!(!db.exists(), "the database was not opened again");
}
