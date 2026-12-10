//! A Lichess permission asked when a feature first needs it, end to end: the feature refused
//! for a missing scope asks to connect again, the browser is sent to Lichess for that scope
//! beside the ones already granted, and the feature works with the new login.

use std::collections::HashMap;

use crate::fixtures::{Reply, http_client, serve};
use crate::signed_in;
use serde_json::json;

const NEW_LOGIN: &str = "Bearer lip_new";

fn query_of(url: &str) -> HashMap<String, String> {
    reqwest::Url::parse(url)
        .expect("a URL")
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_feature_refused_for_a_permission_asks_for_it_through_the_browser_and_then_works() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => Reply::Hang,
        ("POST", "/inbox/Bob") if seen.header("Authorization") == Some(NEW_LOGIN) => {
            Reply::Json(200, json!({ "ok": true }).to_string())
        }
        ("POST", "/inbox/Bob") => Reply::Json(
            403,
            json!({ "error": "Missing scope: msg:write" }).to_string(),
        ),
        ("POST", "/api/token/test") => Reply::Json(
            200,
            json!({ "lip_alice": {
                "userId": "alice",
                "scopes": "board:play,challenge:read,engine:write",
                "expires": null,
            } })
            .to_string(),
        ),
        ("POST", "/api/token") => Reply::Json(
            200,
            json!({ "access_token": "lip_new", "token_type": "Bearer" }).to_string(),
        ),
        ("GET", "/api/account") => Reply::Json(200, json!({ "username": "Alice" }).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let message = || {
        core.call(
            "sendMessage",
            vec![json!("Alice"), json!("Bob"), json!("Good game")],
        )
    };

    assert_eq!(
        message().await.expect("an answer"),
        json!({ "needsReconnect": true })
    );

    let (opened, mut asked_for) = tokio::sync::mpsc::unbounded_channel();
    *profile.host.browser.lock().unwrap() = Some(Box::new(move |url: String| {
        let query = query_of(&url);
        let callback = format!(
            "{}?code=auth_code_1&state={}",
            query["redirect_uri"], query["state"]
        );
        let _ = opened.send(url);
        tokio::spawn(async move {
            let _ = http_client().get(callback).send().await;
        });
    }));
    let connected = core
        .call("connectLichess", Vec::new())
        .await
        .expect("connected");
    assert_eq!(connected["username"], json!("Alice"));

    let url = asked_for
        .recv()
        .await
        .expect("the browser was sent to Lichess");
    assert!(url.starts_with(&format!("{}/oauth?", fixture.base)));
    let query = query_of(&url);
    let scopes: Vec<&str> = query["scope"].split(' ').collect();
    assert!(scopes.contains(&"msg:write"), "{scopes:?}");
    assert!(scopes.contains(&"engine:write"), "{scopes:?}");
    assert!(scopes.contains(&"board:play"), "{scopes:?}");
    assert!(!scopes.contains(&"email:read"), "{scopes:?}");
    assert!(!scopes.contains(&"team:lead"), "{scopes:?}");

    assert_eq!(message().await.expect("an answer"), json!({ "sent": true }));
    let sent = fixture.to("/inbox/Bob");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].header("Authorization"), Some(NEW_LOGIN));
}
