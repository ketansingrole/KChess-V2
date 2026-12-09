//! Closing the core (`Core::close`, the facade's close sequence): an engine search, a Lichess
//! request and a puzzle download that are running when the core closes end, `close` returns, and
//! later calls fail with `The KChess core is closed.`. The Lichess case is `core_close_lichess.rs`.

use crate::support;

use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;
use kchess_core_engine::engine::search;
use serde_json::json;

/// What a closed core answers.
const CLOSED: &str = "The KChess core is closed.";
/// How long closing may take before the test calls it stuck.
const LIMIT: Duration = Duration::from_secs(20);

fn open(dir: &Path, host: &Arc<TestHost>) -> Arc<Core> {
    Arc::new(Core::open(Config::new(dir.to_path_buf()), host.clone()).expect("the profile opens"))
}

#[tokio::test]
async fn closing_twice_is_harmless_and_frees_the_profile() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    // A second core on the same profile is refused while this one runs.
    let refused = Core::open(Config::new(dir.path().to_path_buf()), host.clone());
    assert!(refused.is_err(), "a live profile is not shared");
    core.close().await;
    core.close().await;
    // Once closed, the profile opens again.
    let reopened = Core::open(Config::new(dir.path().to_path_buf()), host.clone());
    assert!(reopened.is_ok(), "a closed profile reopens");
}

/// The close leaves `kchess.db`'s and `puzzles.db`'s write-ahead logs for the next open and
/// does not checkpoint them. Each checkpoint flushed two files to disk, and on a loaded Windows
/// runner each close took up to 1.9 s, so closing the core overran 2 s
/// (`engine_admission::close_drains_and_cancels_a_pending_analysis_start`, 2026-11-26). What
/// the session wrote is read back from the logs.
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
async fn a_closed_core_refuses_later_calls() {
    // A late call must not start the battery and review services again, or reopen the database.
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
    assert_eq!(later.message, CLOSED);
    assert!(!core.analysis_running_for_tests());
    assert!(!db.exists(), "the database was not opened again");
}
