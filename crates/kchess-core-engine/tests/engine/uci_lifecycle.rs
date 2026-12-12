use crate::support;

use std::time::Duration;

use kchess_core_engine::engine::uci::{DEFAULT_DEADLINE, UciController};

const HANDSHAKE: Duration = DEFAULT_DEADLINE;

#[tokio::test]
async fn fails_a_search_whose_engine_closes_its_output_and_keeps_running() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("mute", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let searched = tokio::time::timeout(
        Duration::from_secs(10),
        engine.search("go infinite", |_line: &str| {}, None, None),
    )
    .await
    .expect("the search ends");
    assert_eq!(
        searched.unwrap_err().message,
        "The engine stopped answering."
    );
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the mute engine process exits");
}
