//! The contract shapes as frontends rely on them: wire values, defaults and the method table.

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use kchess_contracts::types::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

/// A game, tournament and challenge as the wire carried them before their speed and perf were
/// typed read back and write out unchanged: a key KChess knows as its value, a newer one Lichess
/// may send as the text it sent, never refused.
#[test]
fn speeds_and_perfs_read_and_write_as_before() {
    fn same<T: Serialize + DeserializeOwned + std::fmt::Debug>(json: serde_json::Value) -> T {
        let read: T = serde_json::from_value(json.clone())
            .unwrap_or_else(|cause| panic!("{json} does not read: {cause}"));
        assert_eq!(serde_json::to_value(&read).expect("written"), json);
        read
    }
    for (speed, perf) in [
        ("blitz", "blitz"),
        ("hyperBullet", "puzzle"),
        ("rapid", "atomic"),
    ] {
        let game: LichessGame = same(json!({
            "id": "AbCd1234", "account": "alice", "createdAt": 1, "lastMoveAt": 2,
            "rated": true, "speed": speed, "perf": perf, "status": "mate", "color": "white",
            "opponent": "bob", "moves": "e4 e5",
        }));
        assert_eq!(game.speed.as_str(), speed);
        assert_eq!(game.perf.as_str(), perf);
        assert_eq!(game.speed.known().is_some(), speed != "hyperBullet");
        let ongoing: OngoingGame = same(json!({
            "gameId": "g", "account": "alice", "opponent": { "name": "bob" },
            "fen": "8/8/8/8/8/8/8/8 w - - 0 1", "lastMove": "e2e4", "isMyTurn": true,
            "variant": "standard", "speed": speed, "rated": false, "playable": true,
        }));
        assert_eq!(ongoing.speed.as_str(), speed);
        let record: SpeedRecord = same(json!({
            "speed": speed, "record": { "total": 1, "win": 1, "loss": 0, "draw": 0 },
        }));
        assert_eq!(record.speed.as_str(), speed);
        let live: LiveGame = same(json!({
            "id": "g", "white": { "name": "a" }, "black": { "name": "b" },
            "variant": "standard", "speed": speed, "finished": false,
        }));
        assert_eq!(live.speed.as_ref().map(|speed| speed.as_str()), Some(speed));
    }
    let event: TournamentSummary = same(json!({
        "id": "t", "system": "arena", "name": "Hourly Puzzle Arena", "status": "created",
        "variant": "standard", "variantName": "Standard", "rated": true,
        "clock": { "limit": 180, "increment": 0 }, "nbPlayers": 3, "startsAt": 1,
        "playable": true, "perf": "puzzle",
    }));
    assert_eq!(event.perf, Some(Named::Other("puzzle".into())));
    let challenge: ChallengeInfo = same(json!({
        "id": "c", "account": "alice", "direction": "in", "opponent": { "name": "bob" },
        "variant": "standard", "variantName": "Standard", "rated": false,
        "speed": "correspondence", "timeControl": { "type": "correspondence", "days": 3 },
        "color": "random", "playable": true, "receivedAt": 5,
    }));
    assert_eq!(challenge.speed, Speed::Correspondence);
}
