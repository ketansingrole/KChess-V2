use kchess_core::{Config, Core};
use serde_json::json;

use crate::support;

#[tokio::test]
async fn a_failed_puzzle_operation_is_logged_once() {
    let dir = tempfile::tempdir().expect("profile");
    let host = support::host();
    let core = Core::open(Config::new(dir.path().to_path_buf()), host.clone()).expect("opens");
    let refused = core
        .call("localPuzzles", vec![json!({ "count": 5 })])
        .await
        .expect_err("no puzzle database yet");
    assert!(
        refused
            .message
            .starts_with("The puzzle database isn't downloaded yet")
    );
    let lines_reporting_the_failure: Vec<String> = host
        .logs()
        .into_iter()
        .filter(|line| line.contains(&refused.message))
        .collect();
    assert_eq!(
        lines_reporting_the_failure,
        [format!(
            "warn [puzzles] Puzzle operation query failed {}",
            refused.message
        )]
    );
    core.close().await;
}
