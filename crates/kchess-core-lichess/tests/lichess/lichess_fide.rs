//! FIDE players over a local Lichess: the search by name, one player by FIDE id and their rating
//! history. Each test pins the request (public, without a login) and the shape it answers.

use crate::fixtures;

use std::sync::Arc;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, lichess_service, serve};
use kchess_contracts::error::ErrorKind;
use kchess_contracts::types::{FidePlayer, FideRatingPoint};
use serde_json::json;

/// A service with a connected account, whose login FIDE reads must never carry.
fn service(base: &str) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

/// Lichess's own example player (`fide-getFidePlayer.json.yaml`).
fn arjun() -> serde_json::Value {
    json!({
        "id": 35009192, "name": "Erigaisi Arjun", "federation": "IND", "year": 2003,
        "title": "GM", "standard": 2746, "rapid": 2740, "blitz": 2766, "gender": "M",
        "photo": { "small": "https://image.lichess.org/s.webp", "medium": "https://image.lichess.org/m.webp" }
    })
}

#[tokio::test]
async fn a_fide_search_asks_by_name_and_reads_each_player() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!([
                arjun(),
                { "id": 35009060, "name": "Erigaisi Keerthana", "federation": "IND", "year": 2002, "gender": "F" },
                { "name": "No id" },
            ])
            .to_string(),
        )
    })
    .await;
    let lichess = service(&fixture.base);

    // Too short to say: nothing is asked.
    assert!(
        lichess
            .search_fide_players(" er ")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(fixture.requests().is_empty());

    let found = lichess
        .search_fide_players(" Erigaisi Arjun ")
        .await
        .unwrap();
    let seen = &fixture.requests()[0];
    assert_eq!(
        (seen.method.as_str(), seen.target.as_str()),
        ("GET", "/api/fide/player?q=Erigaisi+Arjun")
    );
    assert_eq!(seen.header("authorization"), None);
    assert_eq!(
        found,
        [
            FidePlayer {
                id: 35009192,
                name: "Erigaisi Arjun".into(),
                title: Some("GM".into()),
                federation: "IND".into(),
                year: Some(2003),
                inactive: false,
                standard: Some(2746),
                rapid: Some(2740),
                blitz: Some(2766),
            },
            FidePlayer {
                id: 35009060,
                name: "Erigaisi Keerthana".into(),
                federation: "IND".into(),
                year: Some(2002),
                ..FidePlayer::default()
            },
        ]
    );
}

#[tokio::test]
async fn a_fide_player_is_read_by_id_and_kept_for_the_next_look() {
    let fixture = serve(|seen| match seen.path() {
        "/api/fide/player/35009192" => Reply::Json(200, arjun().to_string()),
        // Lichess's example of a player without every value, inactive.
        "/api/fide/player/8700761" => Reply::Json(
            200,
            json!({ "id": 8700761, "name": "Hampus, Sorensen", "federation": "ZAM", "year": null, "inactive": 1 })
                .to_string(),
        ),
        _ => Reply::Json(404, json!({ "error": "Not found" }).to_string()),
    })
    .await;
    let lichess = service(&fixture.base);

    let player = lichess.fide_player(35009192).await.unwrap();
    assert_eq!(player.name, "Erigaisi Arjun");
    assert_eq!(player.standard, Some(2746));
    let seen = &fixture.requests()[0];
    assert_eq!(
        (seen.method.as_str(), seen.target.as_str()),
        ("GET", "/api/fide/player/35009192")
    );
    assert_eq!(seen.header("authorization"), None);
    // Opened again, the player comes from memory.
    assert_eq!(lichess.fide_player(35009192).await.unwrap(), player);
    assert_eq!(fixture.to("/api/fide/player/35009192").len(), 1);

    let sparse = lichess.fide_player(8700761).await.unwrap();
    assert_eq!(
        sparse,
        FidePlayer {
            id: 8700761,
            name: "Hampus, Sorensen".into(),
            federation: "ZAM".into(),
            inactive: true,
            ..FidePlayer::default()
        }
    );

    let missing = lichess.fide_player(1).await.unwrap_err();
    assert_eq!(missing.kind, Some(ErrorKind::NotFound));
    assert_eq!(missing.message, "No FIDE player has the id 1.");
}

#[tokio::test]
async fn a_fide_rating_history_reads_each_month_oldest_first() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            // Lichess's example, its standard points out of order and one unreadable.
            json!({
                "standard": [2026042751, 2026032745, "x"],
                "rapid": [2026012746],
                "blitz": [],
            })
            .to_string(),
        )
    })
    .await;
    let lichess = service(&fixture.base);

    let history = lichess.fide_ratings(35009192).await.unwrap();
    let seen = &fixture.requests()[0];
    assert_eq!(
        (seen.method.as_str(), seen.target.as_str()),
        ("GET", "/api/fide/player/35009192/ratings")
    );
    assert_eq!(seen.header("authorization"), None);
    let point = |year, month, rating| FideRatingPoint {
        year,
        month,
        rating,
    };
    assert_eq!(
        history.standard,
        [point(2026, 3, 2745), point(2026, 4, 2751)]
    );
    assert_eq!(history.rapid, [point(2026, 1, 2746)]);
    assert!(history.blitz.is_empty());
    // Opened again, the history comes from memory.
    lichess.fide_ratings(35009192).await.unwrap();
    assert_eq!(fixture.requests().len(), 1);
}
