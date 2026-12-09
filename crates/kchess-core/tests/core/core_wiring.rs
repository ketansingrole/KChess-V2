//! The core's wiring of the engine services (`crates/kchess-core/src/core.rs`): driven through
//! `Core::call` with a recording host and scripted engines. Covers the
//! battery reading (never waiting on it), the managed engine handoff, the exact event
//! payloads, the busy state of automatic reviews, and closing the core.

use crate::support;

use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;
use kchess_core_engine::engine::scheduler::default_budget;
use serde_json::{Value, json};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const WAIT: Duration = Duration::from_secs(20);

fn profile() -> tempfile::TempDir {
    tempfile::tempdir().expect("temporary profile")
}

fn core(host: &Arc<TestHost>, dir: &Path) -> Core {
    Core::open(Config::new(dir.to_path_buf()), host.clone()).expect("the profile opens")
}

/// `script` as the configured engine, with no live game blocking it.
async fn with_engine(core: &Core, script: &str) {
    support::save_engine_path(core, script);
    core.call("resumeOnline", vec![])
        .await
        .expect("no game to resume");
}

/// A frontend reads events as their contract types: each recorded payload of an event's shape
/// is read as its event and crosses again with the same bytes.
#[test]
fn typed_events_cross_as_recorded() {
    use kchess_contracts::CoreEvent;
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/wire");
    // The challenge listing is recorded by the Lichess service's tests, the analysis and the
    // review by the engine service's.
    let lichess = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kchess-core-lichess/tests/wire");
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kchess-core-engine/tests/wire");
    for (name, folder, recording) in [
        ("engine:analysis", &engine, "engine-analysis.completed"),
        ("review:update", &engine, "review-update.complete"),
        ("review:status", &core, "review-status.failed"),
        ("challenges:update", &lichess, "challenges.listed"),
        ("settings:saved", &core, "settings"),
        ("settings:saved", &core, "saveSettings"),
    ] {
        let path = folder.join(format!("{recording}.json"));
        let recorded = std::fs::read_to_string(&path).expect("the recording");
        let payload: Value = serde_json::from_str(&recorded).expect("JSON");
        let event = CoreEvent::from_wire(name, payload).expect("the event's shape");
        support::wire::assert_recorded(&path, recording, &event.into_payload().unwrap());
    }
}

#[tokio::test]
async fn account_calls_use_the_username_as_validated() {
    // `" Alice "` passed validation trimmed but reached the store untrimmed, matching nothing.
    let dir = profile();
    let host = TestHost::new();
    let core = core(&host, dir.path());
    core.call("addAccount", vec![json!("Alice")])
        .await
        .expect("added");
    let data = core
        .call("removeAccount", vec![json!(" Alice ")])
        .await
        .expect("removed");
    assert_eq!(data["accounts"], json!([]));
    core.close().await;
}

/// The embedding frontend says who it is: a command line has no window, so no connection alerts
/// until a window connects, and each change of owner is reported once as `alerts:owner`.
#[tokio::test]
async fn the_embedding_frontend_and_each_window_move_the_alert_owner() {
    use kchess_core::connection::{APP, Capability, ClientInfo};
    let host = TestHost::new();
    let dir = profile();
    let core = core(&host, dir.path());
    let client = |kind: &str, capabilities: Vec<Capability>| ClientInfo {
        kind: kind.into(),
        release: String::new(),
        capabilities,
    };
    core.embedded_by(client("cli", vec![]));
    assert_eq!(core.connections().info(APP).expect("the app").kind, "cli");
    let window = core.connect(client("gpui", vec![Capability::Focus]));
    core.focus(window, true);
    core.disconnect(window);
    assert_eq!(
        host.named("alerts:owner"),
        vec![
            json!({ "connection": null }),
            json!({ "connection": window }),
            json!({ "connection": null }),
        ]
    );
    core.close().await;
}

