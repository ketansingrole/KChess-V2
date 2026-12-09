use super::Prefs;
use crate::widgets::speed_label;
use kchess_contracts::types::{PositionLookupKind, Speed};
use shakmaty::Color;

use serde_json::json;

/// A view preference holds no nulls: either side, stored as one, made every save of the
/// explorer's settings fail, which then kept an update from installing.
#[test]
fn every_side_saves_as_a_view_preference() {
    for side in [None, Some(Color::White), Some(Color::Black)] {
        let prefs = Prefs {
            db_color: side,
            ..Prefs::default()
        };
        let saved = json!(prefs);
        assert!(
            saved
                .as_object()
                .unwrap()
                .values()
                .all(|value| !value.is_null()),
            "{saved}"
        );
        let read: Prefs = serde_json::from_value(saved).unwrap();
        assert_eq!(read.db_color, side);
    }
}

/// The preference an earlier version stored reads as it did when its values are all known,
/// and saves back the same; a value this app does not know reads as the default.
#[test]
fn stored_preferences_still_load() {
    let stored = json!({
        "kind": "player",
        "speeds": ["bullet", "correspondence"],
        "ratings": [1600.0, 2000.0],
        "player": "DrNykterstein",
        "color": "black",
        "since": "2020-01",
        "follow": true,
    });
    let prefs: Prefs = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(prefs.kind, PositionLookupKind::Player);
    assert_eq!(prefs.speeds, [Speed::Bullet, Speed::Correspondence]);
    assert_eq!(prefs.color, Color::Black);
    // Saved back with the settings added since, at their defaults.
    let mut saved = stored.clone();
    for (key, value) in [
        ("database", json!("")),
        ("dbPlayer", json!("")),
        ("minElo", json!(0)),
    ] {
        saved[key] = value;
    }
    assert_eq!(json!(prefs), saved);

    let odd: Prefs = serde_json::from_value(json!({
        "kind": "lichess",
        "speeds": ["blitz", "hyperBullet"],
        "color": "green",
    }))
    .unwrap();
    assert_eq!(odd.kind, PositionLookupKind::Opening);
    assert_eq!(odd.speeds, [Speed::Blitz]);
    assert_eq!(odd.color, Color::White);
    let empty: Prefs = serde_json::from_value(json!({ "speeds": "fast" })).unwrap();
    assert_eq!(empty.speeds, Vec::<Speed>::new());
    assert_eq!(speed_label(Speed::Correspondence), "Corr");
    assert_eq!(speed_label(Speed::UltraBullet), "UltraBullet");
}

// The explorer in a window of its own over a scripted core, driven as a person would: the
// databases chosen, the filters set, a move chosen, a game opened, and what each looked up.
