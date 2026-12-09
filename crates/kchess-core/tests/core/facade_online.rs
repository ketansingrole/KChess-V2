//! The facade's online methods: arguments are checked before anything is sent, account-bound
//! calls without a login ask to reconnect instead of reaching Lichess, and the player lookups
//! reach Lichess as the facade normalised them.

use crate::fixtures::{Recording, Reply, serve};
use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};
use std::sync::Arc;

#[tokio::test]
async fn online_methods_check_their_arguments_and_reach_lichess() {
    let fixture = serve(|seen| match seen.path() {
        "/api/users" => Reply::Json(200, "[]".into()),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(fixture.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Core::open(config, Arc::new(Recording::default())).unwrap();
    let sent = || fixture.requests().len();

    // Invalid arguments are refused before anything reaches Lichess.
    for (method, args, message) in [
        ("startOnline", vec![json!({})], "Invalid game options."),
        (
            "playOnline",
            vec![json!("abcdefgh"), json!("zz")],
            "Invalid move.",
        ),
        (
            "playCorrespondence",
            vec![
                json!("Alice"),
                json!("abcdefgh"),
                json!("not a position"),
                json!(0),
                json!("e2e4"),
            ],
            "Invalid position.",
        ),
        (
            "playCorrespondence",
            vec![
                json!("Alice"),
                json!("abcdefgh"),
                json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"),
                json!(0),
                json!("zz"),
            ],
            "Invalid move.",
        ),
        (
            "importGame",
            vec![Value::Null, json!("1. e4 *")],
            "Invalid account.",
        ),
    ] {
        let error = core.call(method, args).await.unwrap_err();
        assert_eq!(error.message, message, "{method}");
    }
    for (method, args, message) in [
        (
            "playerPerf",
            vec![json!("Alice"), json!("bullet-ish")],
            "Invalid rating category.",
        ),
        (
            "crosstable",
            vec![json!("Alice"), json!("not a name!")],
            "Enter a valid Lichess username.",
        ),
        ("leaderboard", vec![json!(3)], "Invalid rating category."),
        (
            "onlineAction",
            vec![json!("abcdefgh"), json!("explode")],
            "Invalid game action.",
        ),
        (
            "sendChat",
            vec![json!("abcdefgh"), json!("lobby"), json!("hi")],
            "Invalid chat room.",
        ),
        (
            "declineChallenge",
            vec![json!("bad id!"), json!("generic")],
            "Invalid game id.",
        ),
        (
            "setRelation",
            vec![json!("Alice"), json!("Bob"), json!("hug")],
            "Invalid action.",
        ),
        ("profiles", vec![json!("Alice")], "Invalid users."),
        (
            "setBookmark",
            vec![json!("Alice"), json!("cc-l123"), json!(true)],
            "Invalid id.",
        ),
        (
            "addPlayerNote",
            vec![json!("Alice"), json!("Bob"), json!("   ")],
            "Type a note first.",
        ),
        (
            "puzzleReplay",
            vec![json!("Alice"), json!(30), json!("../fork")],
            "Invalid puzzle theme.",
        ),
        ("puzzleRace", vec![json!("nk/w7")], "Invalid puzzle race."),
        ("fidePlayer", vec![json!(0)], "Invalid FIDE id."),
        ("fideRatings", vec![json!("35009192")], "Invalid FIDE id."),
        ("searchFidePlayers", vec![json!(3)], "Invalid search."),
    ] {
        let error = core.call(method, args).await.unwrap_err();
        assert_eq!(error.message, message, "{method}");
    }
    assert_eq!(sent(), 0);

    // Without a login, the account's own calls ask to reconnect and send nothing.
    for (method, args) in [
        ("bookmarkedGames", vec![json!("Alice")]),
        ("relation", vec![json!("Alice"), json!("Bob")]),
        (
            "sendMessage",
            vec![json!("Alice"), json!("Bob"), json!("hi")],
        ),
        (
            "setBookmark",
            vec![json!("Alice"), json!("abcdEFGH"), json!(false)],
        ),
        ("importedGames", vec![json!("Alice")]),
        ("playerNotes", vec![json!("Alice"), json!("Bob")]),
        (
            "addPlayerNote",
            vec![json!("Alice"), json!("Bob"), json!("hi")],
        ),
        (
            "puzzleReplay",
            vec![json!("Alice"), json!(30), json!("mix")],
        ),
    ] {
        assert_eq!(
            core.call(method, args).await.unwrap(),
            json!({ "needsReconnect": true }),
            "{method}"
        );
    }
    assert_eq!(core.call("challenges", vec![]).await.unwrap(), json!([]));
    assert_eq!(core.call("ongoingGames", vec![]).await.unwrap(), json!([]));
    // Opening a game reaches the online session, which needs the account's login first.
    assert_eq!(
        core.call("openGame", vec![json!("Alice"), json!("abcdefgh")])
            .await
            .unwrap_err()
            .message,
        "@Alice's Lichess login is unavailable. Reconnect it in Settings › Accounts."
    );
    // A fresh profile's reviews have nothing waiting.
    crate::support::wire::assert_wire(
        "reviewStatus.idle",
        &core.call("reviewStatus", vec![]).await.unwrap(),
    );
    assert_eq!(
        core.call("reviewStatus", vec![]).await.unwrap(),
        json!({ "waiting": 0 })
    );
    // Cancelling a review no one asked for reaches the reviews and is nothing to them.
    assert_eq!(
        core.call("reviewCancel", vec![json!("0123456789abcdef")])
            .await
            .unwrap(),
        Value::Null
    );
    assert_eq!(
        core.call("cancelOnline", vec![]).await.unwrap(),
        Value::Null
    );
    // A challenge the core does not know is never answered.
    for (method, args) in [
        ("acceptChallenge", vec![json!("abcdefgh")]),
        (
            "declineChallenge",
            vec![json!("abcdefgh"), json!("generic")],
        ),
        ("cancelChallenge", vec![json!("abcdefgh")]),
    ] {
        let error = core.call(method, args).await.unwrap_err();
        assert_eq!(
            error.message, "That challenge is no longer open.",
            "{method}"
        );
    }
    assert_eq!(sent(), 0);

    // Public lookups reach Lichess with the facade's arguments.
    let mut expected = Vec::new();
    for (method, args, target) in [
        (
            "crosstable",
            vec![json!("Alice"), json!("Bob")],
            "GET /api/crosstable/Alice/Bob?matchup=true",
        ),
        (
            "recentGames",
            vec![json!("Alice"), json!(true)],
            "GET /api/games/user/Alice?max=200&moves=false&opening=false&ongoing=false&rated=true",
        ),
        (
            "leaderboard",
            vec![json!("blitz")],
            "GET /api/player/top/100/blitz",
        ),
        ("profiles", vec![json!(["Alice", "Bob"])], "POST /api/users"),
        (
            "searchPlayers",
            vec![json!("ali")],
            "GET /api/player/autocomplete?term=ali&object=true",
        ),
        (
            "activity",
            vec![json!("Alice")],
            "GET /api/user/Alice/activity",
        ),
        (
            "presence",
            vec![json!(["Alice"])],
            "GET /api/users/status?ids=alice&withSignal=true&withGameIds=true",
        ),
        (
            "playerPerf",
            vec![json!("Alice"), json!("blitz")],
            "GET /api/user/Alice/perf/blitz",
        ),
        (
            "searchFidePlayers",
            vec![json!(" Carlsen ")],
            "GET /api/fide/player?q=Carlsen",
        ),
        (
            "fidePlayer",
            vec![json!(1503014)],
            "GET /api/fide/player/1503014",
        ),
        (
            "fideRatings",
            vec![json!(1503014)],
            "GET /api/fide/player/1503014/ratings",
        ),
    ] {
        // The fixture's empty answers are not every endpoint's shape; only the request matters.
        let _ = core.call(method, args).await;
        expected.push(target.to_string());
        let seen: Vec<String> = fixture
            .requests()
            .iter()
            .map(|seen| format!("{} {}", seen.method, seen.target))
            .collect();
        assert_eq!(seen, expected, "{method}");
    }
    assert_eq!(fixture.to("/api/users")[0].body, "Alice,Bob");
    core.close().await;
}
