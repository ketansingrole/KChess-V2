use super::*;

/// A joined tournament keeps the bytes the core wrote by hand: its end a whole number.
#[test]
fn a_joined_tournament_keeps_its_bytes() {
    for text in [
        r#"[{"system":"arena","id":"abcd","account":"Alice","name":"Hourly","until":1700000000000}]"#,
        r#"[{"system":"swiss","id":"efgh","account":"bob","name":"Weekly","until":1.5}]"#,
    ] {
        let joined: Vec<JoinedTournament> = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&joined).unwrap(), text);
    }
}

/// A game saved before `playable` existed is one the Board API can play.
#[test]
fn an_ongoing_game_without_playable_is_playable() {
    let game: OngoingGame = serde_json::from_value(serde_json::json!({
        "gameId": "abcd1234",
        "account": "me",
        "opponent": { "name": "them" },
        "color": "white",
        "fen": "8/8/8/8/8/8/8/8 w - - 0 1",
        "isMyTurn": true,
        "variant": "standard",
        "speed": "blitz",
        "rated": false,
    }))
    .unwrap();
    assert!(game.playable);
}

/// A Lichess variant key reads as the variant KChess knows and writes back as it came: a known
/// key as before, and one KChess does not play (or `fromPosition`) kept as Lichess sent it.
#[test]
fn a_lichess_variant_key_keeps_its_bytes() {
    for (key, known) in [
        ("standard", Some(Variant::Standard)),
        ("kingOfTheHill", Some(Variant::KingOfTheHill)),
        ("fromPosition", None),
        ("bughouse", None),
    ] {
        let text = format!(
            concat!(
                r#"{{"id":"abcd","games":[],"variant":"{key}","rated":true,"#,
                r#""pairAt":1,"scheduledAt":2}}"#
            ),
            key = key
        );
        let bulk: BulkPairing = serde_json::from_str(&text).unwrap();
        assert_eq!(bulk.variant.known(), known, "{key}");
        assert_eq!(bulk.variant.as_str(), key);
        assert_eq!(serde_json::to_string(&bulk).unwrap(), text);
        let live = serde_json::json!({
            "id": "abcd1234",
            "white": { "name": "a" },
            "black": { "name": "b" },
            "variant": key,
            "finished": false,
        });
        let game: LiveGame = serde_json::from_value(live.clone()).unwrap();
        assert_eq!(game.variant.known(), known);
        assert_eq!(serde_json::to_value(&game).unwrap(), live);
    }
    let played = |key: &str| Named::<Variant>::from(key).played();
    assert_eq!(played("fromPosition"), Some(Variant::Standard));
    assert_eq!(played("bughouse"), None);
}

