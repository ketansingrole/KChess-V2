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

/// Work a service stops on its own ("Your games", which follows the player's games) ends as
/// its service ends it, before the core's scope stops what is left. The scope once stopped it
/// first: the keeper was cut off mid-pass and its close logged `Your games stopped: task …
/// was cancelled`.
#[tokio::test]
async fn closing_lets_each_service_end_its_own_work() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    // A pass of the keeper runs, held there as a long rebuild is, when the core closes.
    let hold = core.own_hold_for_tests();
    hold.send_modify(|held| held.holding = true);
    let mut seen = hold.subscribe();
    // The first call starts the background work, "Your games" among it; asking it to settle
    // starts a pass at once.
    core.call("viewPreferences", Vec::new())
        .await
        .expect("a call");
    let settling = {
        let core = Arc::clone(&core);
        tokio::spawn(async move { core.own_games_settled_for_tests().await })
    };
    tokio::time::timeout(LIMIT, seen.wait_for(|held| held.pass_waits))
        .await
        .expect("a pass runs")
        .expect("the hold");
    let closing = {
        let core = Arc::clone(&core);
        tokio::spawn(async move { core.close().await })
    };
    // The pass runs on until the service, closing, waits for it.
    tokio::time::timeout(LIMIT, seen.wait_for(|held| held.close_waits))
        .await
        .expect("the service closes")
        .expect("the hold");
    hold.send_modify(|held| held.holding = false);
    tokio::time::timeout(LIMIT, closing)
        .await
        .expect("close returns")
        .expect("closed");
    settling.await.expect("settled");
    let stopped: Vec<String> = host
        .logs()
        .into_iter()
        .filter(|line| line.contains("Your games"))
        .collect();
    assert!(stopped.is_empty(), "{stopped:#?}");
}

/// Work a call left running in the background (a watch of the accounts, a download's progress,
/// a sync) is the core's: closing stops it and waits for it to end before the database and the
/// profile are let go. Before, it was spawned detached and could write to a closed core.
#[tokio::test]
async fn closing_stops_the_work_a_call_left_running() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Dropped(Arc<AtomicBool>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    let stopped = Arc::new(AtomicBool::new(false));
    // As a call spawns it: in the core's scope, through the core's one way to spawn.
    let guard = Dropped(Arc::clone(&stopped));
    let left = core.scope_for_tests().enter(|| {
        kchess_core::tasks::spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        })
    });
    assert_eq!(core.scope_for_tests().running(), 1);
    tokio::time::timeout(LIMIT, core.close())
        .await
        .expect("close returns");
    assert!(stopped.load(Ordering::SeqCst), "the work stopped");
    assert!(left.await.is_err_and(|ended| ended.is_cancelled()));
    assert_eq!(core.scope_for_tests().running(), 0);
}

#[tokio::test]
async fn closing_ends_an_engine_search_in_flight() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    let engine = support::engine_copy(dir.path(), "search");
    support::save_engine_path(&core, &engine);
    // Assistance waits until the core has confirmed there is no live game.
    core.call("resumeOnline", vec![]).await.expect("resume");

    let search = {
        let core = Arc::clone(&core);
        tokio::spawn(async move {
            core.call(
                "bestMove",
                vec![
                    json!(["e2e4"]),
                    // A level that never plays a random move instead of searching.
                    json!("max"),
                    // The longest think time: the search is still running when the core closes.
                    json!({ "movetime": 5_000 }),
                ],
            )
            .await
        })
    };
    // The engine is searching when the core closes.
    support::until("the engine's search", || {
        support::received(&support::copy_log(&engine))
            .iter()
            .any(|line| line.starts_with("go movetime"))
    })
    .await;

    tokio::time::timeout(LIMIT, core.close())
        .await
        .expect("closing returns while the search runs");
    let answer = tokio::time::timeout(LIMIT, search)
        .await
        .expect("the search ends when the core closes")
        .expect("the search task");
    let error = answer.expect_err("the search was stopped, not answered");
    assert_eq!(error.message, search::SUPERSEDED);

    let later = core
        .call("loadData", vec![])
        .await
        .expect_err("a closed core refuses");
    assert_eq!(later.message, CLOSED);
}

#[tokio::test]
async fn closing_ends_a_puzzle_download_in_flight() {
    let silent = TcpListener::bind("127.0.0.1:0").expect("silent origin");
    let url = format!(
        "http://127.0.0.1:{}/puzzles.csv.zst",
        silent.local_addr().expect("address").port()
    );
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);

    let install = {
        let core = Arc::clone(&core);
        tokio::spawn(async move { core.install_puzzles_for_tests(&url).await })
    };
    let _download = support::accepted(&silent).await;

    tokio::time::timeout(LIMIT, core.close())
        .await
        .expect("closing returns while the download runs");
    let answer = tokio::time::timeout(LIMIT, install)
        .await
        .expect("the download ends when the core closes")
        .expect("the install task");
    // A cancelled download ends without a database: as an error, or as an uninstalled status.
    assert!(
        answer.is_err()
            || answer
                .as_ref()
                .is_ok_and(|status| status["installed"] == json!(false)),
        "the download ended without installing: {answer:?}"
    );

    let later = core
        .call("puzzleDbStatus", vec![])
        .await
        .expect_err("a closed core refuses");
    assert_eq!(later.message, CLOSED);
    drop(silent);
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
