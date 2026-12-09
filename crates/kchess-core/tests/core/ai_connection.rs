//! A ChatGPT plan from sign-in to an explanation, over a local fixture of OpenAI: the browser's
//! trip back, sealed tokens, the model and effort sent, a reply outside the facts thrown away,
//! the saved answer, a spent allowance, a live game, and disconnecting.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::fixtures::{Recording, Reply, default_answers, http_client, serve};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};

const FORK: &str = "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1";

fn stream(text: &str) -> Reply {
    let delta = json!({ "type": "response.output_text.delta", "delta": text });
    let body = format!("data: {delta}\n\ndata: {{\"type\":\"response.completed\"}}\n\n");
    Reply::Text(200, "text/event-stream", body)
}

/// What the review page sends, so this fixture cannot drift from it: neither score here is a mate.
fn request(played: &str) -> Value {
    let review = json!({
        "key": "k", "source": "local", "depth": 18, "complete": true, "updatedAt": 0,
        "fen": FORK,
        "moves": [played],
        "evals": [
            { "cp": 500, "mate": null, "pv": ["b5c7", "e8d7", "c7a8"] },
            { "cp": 0, "pv": ["e8d7"] },
        ],
    });
    let review = serde_json::from_value(review).expect("a stored review");
    serde_json::to_value(
        kchess_domain::coach::review_moment(&review, 0)
            .unwrap()
            .request,
    )
    .expect("the request as JSON")
}

/// 2026-11-11: a connection document this release could not read was taken for no connection,
/// and the next choice of model wrote a fresh one over it, losing the sign-in. It is refused and
/// kept as it is.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_connection_is_kept_rather_than_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Recording::default());
    let config = Config::new(dir.path().to_path_buf());
    let core = Core::open(config, Arc::clone(&host) as Arc<dyn kchess_core::Host>).unwrap();
    let damaged = r#"{"hostId":"urn:uuid:1","sealed":42}"#;
    let database = core.database_for_tests();
    tokio::task::block_in_place(|| {
        database.write(|ctx| {
            ctx.db
                .execute(
                    "INSERT INTO documents (key, body, updatedAt) VALUES ('ai:connection', ?1, 0)",
                    [damaged],
                )
                .map_err(|cause| kchess_contracts::CoreError::new(cause.to_string()))
        })
    })
    .unwrap();

    let unreadable = "The ChatGPT connection saved in this profile could not be read.";
    let status = core.call("aiStatus", vec![]).await.unwrap_err();
    assert_eq!(status.message, unreadable);
    let chosen = core
        .call("aiSetOptions", vec![json!("gpt-a"), json!("low")])
        .await
        .unwrap_err();
    assert_eq!(chosen.message, unreadable);
    let kept =
        tokio::task::block_in_place(|| database.read(kchess_core_store::store::ai::connection))
            .unwrap();
    assert_eq!(kept.as_deref(), Some(damaged));
    core.close().await;
}
