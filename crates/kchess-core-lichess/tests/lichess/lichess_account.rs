//! An account's own settings on Lichess over local fixtures: its preferences read whichever way
//! Lichess writes each one, its email address, and kid mode read and set.

use crate::fixtures;
use crate::lichess_accounts::service;

use std::sync::Arc;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, serve};
use kchess_contracts::types::LichessPreferences;
use kchess_core_lichess::lichess::accounts::{Lichess, Reply as Outcome};
use serde_json::json;

fn alice(base: &str) -> Arc<Lichess> {
    service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

/// Lichess sends some yes-or-no preferences as `true` and others as `1`; a value of a shape it
/// does not expect leaves that preference unread rather than failing the rest.
#[tokio::test]
async fn preferences_are_read_whichever_way_lichess_writes_them() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({ "prefs": {
                "premove": true, "autoQueen": 2, "animation": 3, "coords": 1,
                "destination": 1, "highlight": false, "zen": 0, "blindfold": 0,
                "pieceSet": "cburnett", "theme": "brown", "clockTenths": 1,
                "autoThreefold": "soon"
            }, "language": "en-GB" })
            .to_string(),
        )
    })
    .await;
    let outcome = alice(&fixture.base)
        .account_preferences("Alice")
        .await
        .unwrap();
    assert_eq!(
        outcome,
        Outcome::Done(LichessPreferences {
            premove: Some(true),
            auto_queen: Some(2),
            animation: Some(3),
            coords: Some(1),
            destination: Some(true),
            highlight: Some(false),
            zen: Some(0),
            blindfold: Some(0),
            piece_set: Some("cburnett".into()),
            board_theme: Some("brown".into()),
        })
    );
    let sent = fixture.to("/api/account/preferences");
    assert_eq!(sent[0].header("Authorization"), Some("Bearer lip_alice"));
}

/// A preference of an unexpected shape is left unread; the others still are.
#[tokio::test]
async fn a_preference_of_another_shape_is_left_unread() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({ "prefs": { "premove": "yes", "animation": 2, "pieceSet": "" } }).to_string(),
        )
    })
    .await;
    let Outcome::Done(prefs) = alice(&fixture.base)
        .account_preferences("Alice")
        .await
        .unwrap()
    else {
        panic!("not read");
    };
    assert_eq!(prefs.premove, None);
    assert_eq!(prefs.animation, Some(2));
    assert_eq!(prefs.piece_set, None);
}

#[tokio::test]
async fn the_email_address_and_kid_mode_are_read() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/email" => Reply::Json(200, json!({ "email": "a@example.org" }).to_string()),
        "/api/account/kid" => Reply::Json(200, json!({ "kid": true }).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let lichess = alice(&fixture.base);
    assert_eq!(
        lichess.account_email("Alice").await.unwrap(),
        Outcome::Done("a@example.org".to_string())
    );
    assert_eq!(
        lichess.account_kid("Alice").await.unwrap(),
        Outcome::Done(true)
    );
}

/// Kid mode is set with `v` in the query, as Lichess documents it, not in a form body.
#[tokio::test]
async fn kid_mode_is_set_in_the_query() {
    let fixture = serve(|_| Reply::Json(200, json!({ "ok": true }).to_string())).await;
    let lichess = alice(&fixture.base);
    assert_eq!(
        lichess.set_account_kid("Alice", false).await.unwrap(),
        Outcome::Done(true)
    );
    let sent = fixture.to("/api/account/kid");
    assert_eq!(sent[0].method, "POST");
    assert_eq!(sent[0].query("v").as_deref(), Some("false"));
}

/// A login without the preference scopes asks to reconnect.
#[tokio::test]
async fn a_login_without_the_scope_asks_to_reconnect() {
    let fixture = serve(|_| Reply::Json(403, r#"{"error":"Missing scope"}"#.into())).await;
    let lichess = alice(&fixture.base);
    assert_eq!(
        lichess.account_kid("Alice").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert_eq!(
        lichess.account_email("Alice").await.unwrap(),
        Outcome::NeedsReconnect
    );
}
