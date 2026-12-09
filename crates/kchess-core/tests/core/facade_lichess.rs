//! The facade's Lichess methods for a signed-in account over a local Lichess: each reaches its
//! endpoint, with the account's login when it needs one; position assistance waits until no live game is
//! confirmed; and after logging out, account calls ask to reconnect and send nothing.
use crate::fixtures;
use crate::signed_in;

use fixtures::{Reply, serve};
use serde_json::{Value, json};
use signed_in::ALICE_LOGIN;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// The requests a call sent: without the account's event stream, which the core opens for every
/// signed-in account on its own schedule, so its opening lands in whichever call is running
/// (`cloudEval` and both timeline reads on macOS CI).
fn own_requests(seen: &[fixtures::Request]) -> Vec<fixtures::Request> {
    seen.iter()
        .filter(|seen| seen.path() != "/api/stream/event")
        .cloned()
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lichess_methods_reach_their_endpoints_as_the_account() {
    let fixture = serve(|seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        "/api/user/Bob/activity" => Reply::Json(
            200,
            json!([{ "interval": { "start": 2000, "end": 3000 },
                     "puzzles": { "score": { "win": 2, "loss": 0, "draw": 0 } } }])
            .to_string(),
        ),
        "/api/user/Carol/activity" => Reply::Json(500, "{}".into()),
        "/api/cloud-eval" => Reply::Json(
            200,
            json!({ "fen": START, "knodes": 1000, "depth": 30,
                    "pvs": [{ "moves": "e2e4 e7e5", "cp": 20 }] })
            .to_string(),
        ),
        "/broadcast/round/ijklMNOP/edit" => Reply::Json(
            200,
            json!({ "round": { "id": "ijklMNOP", "name": "Round 1", "ongoing": false,
                               "startsAt": 1_793_058_153_233_i64 },
                    "tour": { "id": "EUHb3ssn", "name": "Club Open" },
                    "study": { "writeable": true } })
            .to_string(),
        ),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;

    // Position assistance is blocked until recovery confirms no live game.
    let blocked = core
        .call("cloudEval", vec![json!(START), json!(1)])
        .await
        .unwrap_err();
    assert_eq!(
        blocked.message,
        "Analysis is unavailable until your Lichess game status is verified."
    );
    core.call("resumeOnline", vec![]).await.unwrap();
    let off = core
        .call("cloudEval", vec![json!(START), json!(1)])
        .await
        .unwrap_err();
    assert_eq!(
        off.message,
        "Cloud evaluation is off. Turn it on in Settings › Cloud evaluation first."
    );
    let mut settings = core.call("settings", vec![]).await.unwrap();
    settings["cloudEval"] = json!(true);
    core.call("saveSettings", vec![settings]).await.unwrap();

    // (method, arguments, the requests it sends, whether they need Alice's login)
    let calls: Vec<(&str, Vec<Value>, Vec<&str>, bool)> = vec![
        (
            "profile",
            vec![json!("Bob")],
            vec!["GET /api/user/Bob"],
            false,
        ),
        (
            "ratingHistory",
            vec![json!("Bob")],
            vec!["GET /api/user/Bob/rating-history"],
            false,
        ),
        ("following", vec![], vec!["GET /api/rel/following"], true),
        (
            "bulkPairing",
            vec![json!("Alice"), json!("rd6H425E")],
            vec!["GET /api/bulk-pairing/rd6H425E"],
            true,
        ),
        (
            "cancelBulkPairing",
            vec![json!("Alice"), json!("rd6H425E")],
            vec!["DELETE /api/bulk-pairing/rd6H425E"],
            true,
        ),
        (
            "startBulkPairingClocks",
            vec![json!("Alice"), json!("rd6H425E")],
            vec!["POST /api/bulk-pairing/rd6H425E/start-clocks"],
            true,
        ),
        (
            "exportGame",
            vec![json!("abcdefgh")],
            vec!["POST /api/games/export/_ids?clocks=true&evals=false&opening=true"],
            false,
        ),
        ("puzzleDaily", vec![], vec!["GET /api/puzzle/daily"], false),
        (
            "puzzleById",
            vec![json!("FPFg0")],
            vec!["GET /api/puzzle/FPFg0"],
            false,
        ),
        (
            "puzzleDashboard",
            vec![json!("Alice"), json!(30)],
            vec!["GET /api/puzzle/dashboard/30"],
            true,
        ),
        (
            "puzzleActivity",
            vec![json!("Alice"), json!(10)],
            vec!["GET /api/puzzle/activity?max=10"],
            true,
        ),
        (
            "stormDashboard",
            vec![json!("Alice"), json!(30)],
            vec!["GET /api/storm/dashboard/Alice?days=30"],
            false,
        ),
        (
            "lichessStudies",
            vec![json!("Alice")],
            vec!["GET /api/study/by/Alice"],
            true,
        ),
        (
            "lichessStudyChapters",
            vec![json!("Alice"), json!("abcdEFGH")],
            vec![
                "GET /api/study/abcdEFGH.pgn?comments=true&variations=true&clocks=false&orientation=true",
            ],
            true,
        ),
        (
            "lichessStudyChapter",
            vec![json!("abcdEFGH"), json!("chap1234")],
            vec![
                "GET /api/study/abcdEFGH/chap1234.pgn?comments=true&variations=true&clocks=false&orientation=true",
            ],
            false,
        ),
        ("tvChannels", vec![], vec!["GET /api/tv/channels"], false),
        (
            "tvChannelGames",
            vec![json!("rapid")],
            vec!["GET /api/tv/rapid?nb=10&moves=true&tags=false&clocks=false&opening=false"],
            false,
        ),
        (
            "currentGame",
            vec![json!("Bob")],
            vec![
                "GET /api/user/Bob/current-game?moves=false&tags=false&clocks=false&evals=false&opening=false",
            ],
            false,
        ),
        (
            "gameChat",
            vec![json!("abcdefgh")],
            vec!["GET /api/game/abcdefgh/chat"],
            false,
        ),
        (
            "liveStreamers",
            vec![],
            vec!["GET /api/streamer/live"],
            false,
        ),
        ("currentSimuls", vec![], vec!["GET /api/simul"], false),
        (
            "broadcasts",
            vec![Value::Null],
            vec!["GET /api/broadcast/top?page=1"],
            false,
        ),
        (
            "broadcastTour",
            vec![json!("abcdEFGH")],
            vec!["GET /api/broadcast/abcdEFGH"],
            false,
        ),
        (
            "broadcastRound",
            vec![json!("abcdEFGH")],
            vec!["GET /api/broadcast/-/-/abcdEFGH"],
            false,
        ),
        (
            "officialBroadcasts",
            vec![],
            vec!["GET /api/broadcast?nb=30"],
            false,
        ),
        (
            "userBroadcasts",
            vec![json!("Bob"), json!(2)],
            vec!["GET /api/broadcast/by/Bob?page=2"],
            false,
        ),
        (
            "myBroadcastRounds",
            vec![json!("Alice")],
            vec!["GET /api/broadcast/my-rounds?nb=100"],
            true,
        ),
        (
            "broadcastPlayers",
            vec![json!("abcdEFGH")],
            vec!["GET /broadcast/abcdEFGH/players"],
            false,
        ),
        (
            "broadcastPlayerGames",
            vec![json!("abcdEFGH"), json!("1503014")],
            vec!["GET /broadcast/abcdEFGH/players/1503014"],
            false,
        ),
        (
            "broadcastTeams",
            vec![json!("abcdEFGH")],
            vec!["GET /broadcast/abcdEFGH/teams/standings"],
            false,
        ),
        (
            "createBroadcast",
            vec![
                json!("Alice"),
                json!({ "name": "Club Open", "visibility": "public" }),
            ],
            vec!["POST /broadcast/new"],
            true,
        ),
        (
            "updateBroadcast",
            vec![
                json!("Alice"),
                json!("abcdEFGH"),
                json!({ "name": "Club Open", "visibility": "public" }),
            ],
            vec!["POST /broadcast/abcdEFGH/edit"],
            true,
        ),
        (
            "createBroadcastRound",
            vec![
                json!("Alice"),
                json!("abcdEFGH"),
                json!({ "name": "Round 1" }),
            ],
            vec!["POST /broadcast/abcdEFGH/new"],
            true,
        ),
        (
            "updateBroadcastRound",
            vec![
                json!("Alice"),
                json!("ijklMNOP"),
                json!({ "name": "Round 1" }),
            ],
            vec!["POST /broadcast/round/ijklMNOP/edit?patch=true"],
            true,
        ),
        (
            "resetBroadcastRound",
            vec![json!("Alice"), json!("ijklMNOP")],
            vec!["POST /api/broadcast/round/ijklMNOP/reset"],
            true,
        ),
        (
            "pushBroadcastRound",
            vec![json!("Alice"), json!("ijklMNOP"), json!("1. e4 *")],
            vec!["POST /api/broadcast/round/ijklMNOP/push"],
            true,
        ),
        (
            "cloudEval",
            vec![json!(START), json!(1)],
            vec!["GET /api/cloud-eval"],
            false,
        ),
        (
            "syncGames",
            vec![json!("Alice")],
            vec![
                // The play time it syncs to, from the public profiles.
                "POST /api/users",
                "GET /api/games/user/Alice?max=1000&ongoing=true&opening=true&moves=true&pgnInJson=true&clocks=true&evals=true&accuracy=true",
            ],
            true,
        ),
        (
            "bookmarkedGames",
            vec![json!("Alice")],
            vec!["GET /api/games/export/bookmarks?max=100&moves=false&opening=true"],
            true,
        ),
        (
            "setBookmark",
            vec![json!("Alice"), json!("abcdEFGH"), json!(true)],
            vec!["POST /bookmark/abcdEFGH?v=true"],
            true,
        ),
        (
            "importedGames",
            vec![json!("Alice")],
            vec!["GET /api/games/export/imports"],
            true,
        ),
        ("topPlayers", vec![], vec!["GET /api/player"], false),
        (
            "playerNotes",
            vec![json!("Alice"), json!("Bob")],
            vec!["GET /api/user/Bob/note"],
            true,
        ),
        (
            "addPlayerNote",
            vec![json!("Alice"), json!("Bob"), json!("plays the London")],
            vec!["POST /api/user/Bob/note"],
            true,
        ),
        (
            "puzzleReplay",
            vec![json!("Alice"), json!(30), json!("fork")],
            vec!["GET /api/puzzle/replay/30/fork"],
            true,
        ),
        (
            "puzzleRace",
            vec![json!("nkEw7")],
            vec!["GET /api/racer/nkEw7"],
            true,
        ),
        (
            "relation",
            vec![json!("Alice"), json!("Bob")],
            vec!["GET /api/user/Bob"],
            true,
        ),
        (
            "sendMessage",
            vec![json!("Alice"), json!("Bob"), json!("hi")],
            vec!["POST /inbox/Bob"],
            true,
        ),
        (
            "setRelation",
            vec![json!("Alice"), json!("Bob"), json!("follow")],
            vec!["POST /api/rel/follow/Bob"],
            true,
        ),
        (
            "importGame",
            vec![json!("Alice"), json!("1. e4 *")],
            vec!["POST /api/import"],
            true,
        ),
        (
            "createGameLink",
            vec![
                json!({ "minutes": 10, "increment": 0, "color": "random", "rated": false,
                         "account": "Alice" }),
            ],
            vec!["POST /api/challenge/open"],
            true,
        ),
        (
            "cancelGameLink",
            vec![json!("Alice"), json!("Bm9vM8bj")],
            vec!["POST /api/challenge/Bm9vM8bj/cancel"],
            true,
        ),
        (
            "showChallenge",
            vec![json!("Alice"), json!("Chal1234")],
            vec!["GET /api/challenge/Chal1234/show"],
            true,
        ),
        (
            "onlineBots",
            vec![],
            vec!["GET /api/bot/online?nb=50"],
            false,
        ),
        (
            "accountPreferences",
            vec![json!("Alice")],
            vec!["GET /api/account/preferences"],
            true,
        ),
        (
            "accountEmail",
            vec![json!("Alice")],
            vec!["GET /api/account/email"],
            true,
        ),
        (
            "accountKid",
            vec![json!("Alice")],
            vec!["GET /api/account/kid"],
            true,
        ),
        (
            "setAccountKid",
            vec![json!("Alice"), json!(true)],
            vec!["POST /api/account/kid?v=true"],
            true,
        ),
        (
            "tournamentResults",
            vec![json!("Done1234"), json!(25)],
            vec!["GET /api/tournament/Done1234/results?nb=25"],
            false,
        ),
        (
            "tournamentTeams",
            vec![json!("Done1234")],
            vec!["GET /api/tournament/Done1234/teams"],
            false,
        ),
        (
            "createdTournaments",
            vec![json!("Bob")],
            vec!["GET /api/user/Bob/tournament/created?nb=30"],
            false,
        ),
        (
            "playedTournaments",
            vec![json!("Bob")],
            vec!["GET /api/user/Bob/tournament/played?nb=30&performance=true"],
            false,
        ),
        (
            "updateTournament",
            vec![
                json!("Alice"),
                json!("Mine1234"),
                json!({ "clockTime": 3, "clockIncrement": 2, "minutes": 60, "variant": "standard", "rated": true }),
            ],
            vec!["POST /api/tournament/Mine1234"],
            true,
        ),
        (
            "updateTeamBattle",
            vec![
                json!("Alice"),
                json!("Mine1234"),
                json!(["club", "rivals"]),
                json!(3),
            ],
            vec!["POST /api/tournament/team-battle/Mine1234"],
            true,
        ),
        (
            "terminateTournament",
            vec![json!("arena"), json!("Mine1234"), json!("Alice")],
            vec!["POST /api/tournament/Mine1234/terminate"],
            true,
        ),
        (
            "createSwiss",
            vec![
                json!("Alice"),
                json!("club"),
                json!({ "clockLimit": 300, "clockIncrement": 2, "nbRounds": 7, "variant": "standard", "rated": true }),
            ],
            vec!["POST /api/swiss/new/club"],
            true,
        ),
        (
            "updateSwiss",
            vec![
                json!("Alice"),
                json!("Swiss123"),
                json!({ "clockLimit": 300, "clockIncrement": 2, "nbRounds": 7, "variant": "standard", "rated": true }),
            ],
            vec!["POST /api/swiss/Swiss123/edit"],
            true,
        ),
        (
            "scheduleSwissRound",
            vec![
                json!("Alice"),
                json!("Swiss123"),
                json!(1_793_559_600_000i64),
            ],
            vec!["POST /api/swiss/Swiss123/schedule-next-round"],
            true,
        ),
        (
            "terminateTournament",
            vec![json!("swiss"), json!("Swiss123"), json!("Alice")],
            vec!["POST /api/swiss/Swiss123/terminate"],
            true,
        ),
        (
            "swissTrf",
            vec![json!("Swiss123")],
            vec!["GET /swiss/Swiss123.trf"],
            false,
        ),
        (
            "teamsOf",
            vec![json!("Alice")],
            vec!["GET /api/team/of/Alice"],
            true,
        ),
        (
            "searchTeams",
            vec![],
            vec!["GET /api/team/all?page=1"],
            false,
        ),
        (
            "searchTeams",
            vec![json!("coders"), json!(2)],
            vec!["GET /api/team/search?text=coders&page=2"],
            false,
        ),
        (
            "team",
            vec![json!("club"), json!("Alice")],
            vec!["GET /api/team/club"],
            true,
        ),
        (
            "teamTournaments",
            vec![json!("club")],
            vec![
                "GET /api/team/club/arena?max=10",
                "GET /api/team/club/swiss?max=10",
            ],
            false,
        ),
        (
            "teamMembers",
            vec![json!("club"), json!("Alice")],
            vec!["GET /api/team/club/users"],
            true,
        ),
        (
            "joinTeam",
            vec![json!("Alice"), json!("club")],
            vec!["POST /team/club/join"],
            true,
        ),
        (
            "leaveTeam",
            vec![json!("Alice"), json!("club")],
            vec!["POST /team/club/quit"],
            true,
        ),
        (
            "teamUpdates",
            vec![json!("Alice")],
            vec!["GET /team/updates?page=1"],
            true,
        ),
        (
            "teamUpdates",
            vec![json!("Alice"), json!("club"), json!(3)],
            vec!["GET /team/updates/club?page=3"],
            true,
        ),
        (
            "teamRequests",
            vec![json!("Alice"), json!("club")],
            vec!["GET /api/team/club/requests"],
            true,
        ),
        (
            "answerTeamRequest",
            vec![json!("Alice"), json!("club"), json!("Bob"), json!(true)],
            vec!["POST /api/team/club/request/Bob/accept"],
            true,
        ),
        (
            "answerTeamRequest",
            vec![json!("Alice"), json!("club"), json!("Bob"), json!(false)],
            vec!["POST /api/team/club/request/Bob/decline"],
            true,
        ),
        (
            "kickTeamMember",
            vec![json!("Alice"), json!("club"), json!("Bob")],
            vec!["POST /api/team/club/kick/Bob"],
            true,
        ),
        (
            "messageTeam",
            vec![json!("Alice"), json!("club"), json!("Swiss tonight")],
            vec!["POST /team/club/pm-all"],
            true,
        ),
    ];
    let mut answers = std::collections::HashMap::new();
    for (method, args, expected, signed) in calls {
        let before = fixture.requests().len();
        answers.insert(method, core.call(method, args).await);
        let sent = own_requests(&fixture.requests()[before..]);
        let targets: Vec<String> = sent
            .iter()
            .map(|seen| {
                format!(
                    "{} {}",
                    seen.method,
                    seen.target.split("?fen").next().unwrap()
                )
            })
            .collect();
        let expected: Vec<String> = expected.iter().map(|target| target.to_string()).collect();
        assert_eq!(targets, expected, "{method}");
        if signed {
            for seen in sent.iter().filter(|seen| seen.target != "/api/users") {
                assert_eq!(seen.header("Authorization"), Some(ALICE_LOGIN), "{method}");
            }
        }
    }
    assert_eq!(
        answers["sendMessage"].as_ref().unwrap(),
        &json!({ "sent": true })
    );
    assert_eq!(answers["setRelation"].as_ref().unwrap(), &json!(true));
    let round = answers["updateBroadcastRound"].as_ref().unwrap();
    assert_eq!(round["id"], json!("ijklMNOP"), "{round}");
    assert_eq!(round["startsAt"], json!(1_793_058_153_233_i64), "{round}");
    assert_eq!(answers["setBookmark"].as_ref().unwrap(), &json!(true));
    assert_eq!(answers["addPlayerNote"].as_ref().unwrap(), &json!(true));
    assert_eq!(
        answers["relation"].as_ref().unwrap(),
        &json!({ "following": false, "blocking": false })
    );
    assert_eq!(answers["cloudEval"].as_ref().unwrap()["depth"], json!(30));
    crate::support::wire::assert_wire("cloudEval.dispatch", answers["cloudEval"].as_ref().unwrap());
    assert_eq!(
        fixture.to("/api/cloud-eval")[0].query("multiPv").as_deref(),
        Some("1")
    );
    let channels = answers["tvChannels"].as_ref().unwrap();
    assert_eq!(channels[0], json!({ "key": "best", "label": "Top rated" }));
    // The import's answer is checked, not trusted.
    assert_eq!(
        answers["importGame"].as_ref().unwrap_err().message,
        "Lichess returned an invalid import response."
    );
    // A second cloud evaluation of the position is served from the cache.
    core.call("cloudEval", vec![json!(START), json!(1)])
        .await
        .unwrap();
    assert_eq!(fixture.to("/api/cloud-eval").len(), 1);

    // The timeline is the Following list's public activity, a player who fails left out; Lichess's
    // own timeline answers only its mobile app.
    core.call("addFriends", vec![json!(["Bob", "Carol"])])
        .await
        .unwrap();
    let before = fixture.requests().len();
    let timeline = core.call("timeline", vec![]).await.unwrap();
    // One at a time, in the list's order: a burst gets a minute's lockout from Lichess.
    let asked: Vec<String> = own_requests(&fixture.requests()[before..])
        .iter()
        .map(|seen| format!("{} {}", seen.method, seen.target))
        .collect();
    assert_eq!(
        asked,
        ["GET /api/user/Bob/activity", "GET /api/user/Carol/activity"]
    );
    assert_eq!(
        timeline,
        json!([{ "date": 2000.0, "player": "Bob",
                  "item": { "kind": "puzzles", "text": "Solved 2 puzzles" } }])
    );
    // Read again soon, Bob's activity comes from the cache; Carol's failure is asked again.
    let before = fixture.requests().len();
    core.call("timeline", vec![]).await.unwrap();
    let asked: Vec<String> = own_requests(&fixture.requests()[before..])
        .iter()
        .map(|seen| format!("{} {}", seen.method, seen.target))
        .collect();
    assert_eq!(asked, ["GET /api/user/Carol/activity"]);

    // Logging out revokes the login on Lichess; then account calls ask to reconnect.
    core.call("logout", vec![json!("Alice")]).await.unwrap();
    let revoked = fixture.to("/api/token");
    assert_eq!(revoked[0].method, "DELETE");
    assert_eq!(revoked[0].header("Authorization"), Some(ALICE_LOGIN));
    let before = fixture.requests().len();
    assert_eq!(
        core.call("bookmarkedGames", vec![json!("Alice")])
            .await
            .unwrap(),
        json!({ "needsReconnect": true })
    );
    assert_eq!(
        core.call("leaveTeam", vec![json!("Alice"), json!("club")])
            .await
            .unwrap(),
        json!({ "needsReconnect": true })
    );
    assert_eq!(
        core.call("showChallenge", vec![json!("Alice"), json!("Chal1234")])
            .await
            .unwrap(),
        json!({ "needsReconnect": true })
    );
    assert_eq!(fixture.requests().len(), before);
    core.close().await;
}
