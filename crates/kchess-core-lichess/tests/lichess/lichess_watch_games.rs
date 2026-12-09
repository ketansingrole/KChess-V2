//! Watch's lists of live games over local fixtures: a player's current game, a game's spectator
//! chat, a TV channel's other games, the live streamers, the current simuls, and the games streams (the players'
//! games against each other, and boards side by side with games added to them).

use crate::fixtures;
use crate::support::until;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, Request, lichess_service, serve};
use kchess_contracts::types::{ChatRoom, GamesUpdate};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::watch::{
    GameStreams, current_game, current_simuls, game_chat, live_streamers, tv_channel_games,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

fn service(base: &str, host: &Arc<Recording>) -> Arc<Lichess> {
    lichess_service(
        base,
        host,
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
    )
}

/// The `watch:games` updates the host was sent, in order.
fn updates(host: &Recording) -> Vec<GamesUpdate> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "watch:games")
        .map(|(_, payload)| serde_json::from_value(payload.clone()).unwrap())
        .collect()
}

fn line(value: Value) -> String {
    format!("{value}\n")
}

#[tokio::test]
async fn a_players_current_game_is_asked_for_without_its_moves() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/user/Bob/current-game" => Reply::Json(
            200,
            json!({ "id": "abcdEFGH", "status": "started", "players": {} }).to_string(),
        ),
        "/api/user/Carol/current-game" => Reply::Json(
            200,
            json!({ "id": "doneGAME", "status": "mate" }).to_string(),
        ),
        _ => Reply::Json(404, json!({ "error": "Not found" }).to_string()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = service(&fixture.base, &host);

    let playing = current_game(&lichess, "Bob").await.unwrap();
    assert_eq!(playing.game_id, "abcdEFGH");
    assert!(playing.ongoing);
    let asked = &fixture.to("/api/user/Bob/current-game")[0];
    assert_eq!(asked.method, "GET");
    assert_eq!(
        asked.query_string(),
        "moves=false&tags=false&clocks=false&evals=false&opening=false"
    );
    // JSON, not the PGN Lichess sends by default.
    assert_eq!(asked.header("accept"), Some("application/json"));
    assert_eq!(asked.header("authorization"), None);

    // The last game they finished is theirs too, but not one being played.
    let last = current_game(&lichess, "Carol").await.unwrap();
    assert_eq!(last.game_id, "doneGAME");
    assert!(!last.ongoing);

    let nobody = current_game(&lichess, "Nobody").await.unwrap_err();
    assert_eq!(nobody.kind, Some(kchess_contracts::ErrorKind::NotFound));
}

#[tokio::test]
async fn a_games_spectator_chat_reads_its_lines() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/game/abcdEFGH/chat" => Reply::Json(
            200,
            json!({ "lines": [
                { "text": "Have fun!", "user": "iryna" },
                { "text": "Good luck", "user": "fatima" },
                { "user": "broken" },
            ] })
            .to_string(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let chat = game_chat(&service(&fixture.base, &host), "abcdEFGH")
        .await
        .unwrap();
    assert_eq!(fixture.to("/api/game/abcdEFGH/chat")[0].method, "GET");
    let lines: Vec<(&str, &str)> = chat
        .iter()
        .map(|line| (line.user.as_str(), line.text.as_str()))
        .collect();
    // A line without its text is left out.
    assert_eq!(lines, [("iryna", "Have fun!"), ("fatima", "Good luck")]);
    assert!(chat.iter().all(|line| line.room == ChatRoom::Spectator));
}

/// Lichess has no spectators' chat until someone speaks in it, and answers "not found": the chat
/// read as a failure to a watcher, and settled no chat line sent there.
#[tokio::test]
async fn a_spectators_chat_nobody_spoke_in_is_empty() {
    let fixture =
        serve(|_: &Request| Reply::Json(404, json!({ "error": "Not found" }).to_string())).await;
    let host = Arc::new(Recording::default());
    let chat = game_chat(&service(&fixture.base, &host), "abcdEFGH")
        .await
        .unwrap();
    assert!(chat.is_empty());
}

#[tokio::test]
async fn a_tv_channels_games_show_where_their_moves_have_reached() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/tv/rapid" => Reply::Text(
            200,
            "application/x-ndjson",
            [
                json!({
                    "id": "uMfNoaRi", "variant": "standard", "speed": "rapid",
                    "status": "started", "moves": "e4 c5",
                    "players": {
                        "white": { "user": { "name": "Heisenberg01", "title": "FM" }, "rating": 3205 },
                        "black": { "user": { "name": "Bandonio" }, "rating": 2938 },
                    },
                }),
                json!({ "id": "noMoves1", "status": "started" }),
            ]
            .map(line)
            .concat(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let games = tv_channel_games(&service(&fixture.base, &host), "rapid")
        .await
        .unwrap();
    let asked = &fixture.to("/api/tv/rapid")[0];
    assert_eq!(asked.method, "GET");
    assert_eq!(
        asked.query_string(),
        "nb=10&moves=true&tags=false&clocks=false&opening=false"
    );
    assert_eq!(asked.header("accept"), Some("application/x-ndjson"));
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].id, "uMfNoaRi");
    assert_eq!(games[0].white.name, "Heisenberg01");
    assert_eq!(games[0].white.title.as_deref(), Some("FM"));
    assert_eq!(games[0].black.rating, Some(2938.0));
    assert_eq!(
        games[0].fen.as_deref(),
        Some("rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1")
    );
    assert_eq!(games[0].last_move.as_deref(), Some("c7c5"));
    assert!(!games[0].finished);
    // A game without moves is at its start.
    assert_eq!(
        games[1].fen.as_deref(),
        Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
    );
}

#[tokio::test]
async fn live_streamers_are_listed_with_their_streams_title() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/streamer/live" => Reply::Json(
            200,
            json!([
                {
                    "name": "lefonghua", "title": "FM", "id": "lefonghua",
                    "stream": { "service": "twitch", "status": "Analyzing games", "lang": "en" },
                    "streamer": { "name": "Lefong Hua", "headline": "Coach from Montreal" },
                },
                { "name": "quiet", "id": "quiet", "streamer": { "headline": "Just chess" } },
                { "id": "nameless" },
            ])
            .to_string(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let streamers = live_streamers(&service(&fixture.base, &host))
        .await
        .unwrap();
    assert_eq!(fixture.to("/api/streamer/live")[0].method, "GET");
    assert_eq!(
        serde_json::to_value(&streamers).unwrap(),
        json!([
            { "name": "lefonghua", "title": "FM", "status": "Analyzing games",
              "headline": "Coach from Montreal" },
            { "name": "quiet", "headline": "Just chess" },
        ])
    );
}

/// Running simuls come first, each with its host's game; those still taking players follow,
/// with when they start. A finished simul and an unreadable entry are left out.
#[tokio::test]
async fn current_simuls_list_running_ones_first_with_the_hosts_game() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/simul" => Reply::Json(
            200,
            json!({
                "pending": [],
                "created": [{
                    "id": "dsVfCEjB", "name": "FM daddystrength",
                    "fullName": "FM daddystrength simul",
                    "host": { "name": "daddystrength", "id": "daddystrength", "title": "FM",
                              "rating": 2223, "online": true },
                    "variants": [{ "key": "standard", "icon": "", "name": "Standard" }],
                    "isCreated": true, "isRunning": false, "isFinished": false,
                    "nbApplicants": 9, "nbPairings": 0, "estimatedStartAt": 1793058070241u64,
                }],
                "started": [
                    {
                        "id": "GacoD8J6", "name": "ian7272", "fullName": "ian7272 simul",
                        "host": { "name": "ian7272", "id": "ian7272", "rating": 1235,
                                  "gameId": "fmkhsW6M" },
                        "variants": [
                            { "key": "standard", "name": "Standard" },
                            { "key": "chess960", "name": "Chess960" },
                        ],
                        "isCreated": false, "isRunning": true, "isFinished": false,
                        "nbApplicants": 0, "nbPairings": 6,
                    },
                    { "id": "nohost" },
                ],
                "finished": [{
                    "id": "oldOne12", "name": "old", "fullName": "old simul",
                    "host": { "name": "old", "id": "old" }, "variants": [],
                    "isCreated": false, "isRunning": false, "isFinished": true,
                    "nbApplicants": 0, "nbPairings": 3,
                }],
            })
            .to_string(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let simuls = current_simuls(&service(&fixture.base, &host))
        .await
        .unwrap();
    assert_eq!(fixture.to("/api/simul")[0].method, "GET");
    assert_eq!(
        serde_json::to_value(&simuls).unwrap(),
        json!([
            { "id": "GacoD8J6", "name": "ian7272 simul", "host": "ian7272", "hostRating": 1235,
              "hostGame": "fmkhsW6M", "variants": ["Standard", "Chess960"], "running": true,
              "applicants": 0, "pairings": 6 },
            { "id": "dsVfCEjB", "name": "FM daddystrength simul", "host": "daddystrength",
              "hostTitle": "FM", "hostRating": 2223, "variants": ["Standard"], "running": false,
              "applicants": 9, "pairings": 0, "startsAt": 1793058070241u64 },
        ])
    );
}

/// A games-stream record of `id`, between `white` and `black`, as Lichess sends it.
fn streamed(id: &str, white: &str, black: &str, status: &str, winner: Option<&str>) -> String {
    let mut game = json!({
        "id": id, "rated": false, "variant": "standard", "speed": "blitz",
        "status": if status == "started" { 20 } else { 30 },
        "statusName": status,
        "players": { "white": { "userId": white, "rating": 1500 },
                     "black": { "userId": black, "rating": 1600 } },
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    line(game)
}

#[tokio::test]
async fn the_players_games_stream_lists_the_games_being_played_until_they_end() {
    let (send, receive) = mpsc::unbounded_channel::<String>();
    let receive = Mutex::new(Some(receive));
    let fixture = serve(move |seen: &Request| match seen.path() {
        "/api/stream/games-by-users" => match receive.lock().unwrap().take() {
            Some(receive) => Reply::Stream(receive),
            None => Reply::Hang,
        },
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let streams = GameStreams::new(service(&fixture.base, &host), host.clone());
    let session = streams.follow_players(vec!["Alice".into(), "bob".into()]);

    let opened = fixture
        .wait_for("the stream", |seen| !seen.is_empty())
        .await;
    assert_eq!(opened[0].method, "POST");
    assert_eq!(
        opened[0].target,
        "/api/stream/games-by-users?withCurrentGames=true"
    );
    assert_eq!(opened[0].body, "Alice,bob");
    assert_eq!(opened[0].header("authorization"), None);
    // It says when it opens, so none playing reads as none rather than unknown.
    until("the stream open", || !updates(&host).is_empty()).await;
    assert!(updates(&host)[0].games.is_empty());

    send.send(streamed("Game0001", "alice", "bob", "started", None))
        .unwrap();
    until("the game listed", || {
        updates(&host)
            .last()
            .is_some_and(|update| update.games.len() == 1)
    })
    .await;
    let listed = updates(&host).last().cloned().unwrap();
    assert_eq!(listed.session, session);
    assert_eq!(listed.games[0].id, "Game0001");
    assert_eq!(listed.games[0].white.name, "alice");
    assert_eq!(listed.games[0].black.rating, Some(1600.0));

    // The game ends: it leaves the list.
    send.send(streamed("Game0001", "alice", "bob", "mate", Some("white")))
        .unwrap();
    until("the game gone", || {
        updates(&host)
            .last()
            .is_some_and(|update| update.games.is_empty())
    })
    .await;

    // Stopped, it reports nothing more, and its end is not a failure.
    streams.stop(session);
    let sent = updates(&host).len();
    send.send(streamed("Game0002", "alice", "bob", "started", None))
        .ok();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(updates(&host).len(), sent);
    assert!(!host.logged().contains("failed"), "{}", host.logged());
}

#[tokio::test]
async fn a_players_games_stream_that_fails_says_why_and_ends() {
    let fixture = serve(|_: &Request| Reply::Json(503, String::new())).await;
    let host = Arc::new(Recording::default());
    let streams = GameStreams::new(service(&fixture.base, &host), host.clone());
    let session = streams.follow_players(vec!["Alice".into()]);
    until("the end", || {
        updates(&host)
            .last()
            .is_some_and(|update| update.ended == Some(true))
    })
    .await;
    let ended = updates(&host).last().cloned().unwrap();
    assert_eq!(ended.session, session);
    assert_eq!(
        ended.error.as_deref(),
        Some("Lichess isn't working right now. Try again shortly.")
    );
}

/// A game's export line at its start plus `moves`.
fn exported(id: &str, moves: &str, status: &str) -> String {
    line(json!({
        "id": id, "variant": "standard", "speed": "blitz", "status": status, "moves": moves,
        "players": { "white": { "user": { "name": "Alice" }, "rating": 1500 },
                     "black": { "user": { "name": "Bob" }, "rating": 1600 } },
    }))
}

#[tokio::test]
async fn boards_side_by_side_show_each_position_and_take_more_games() {
    let (send, receive) = mpsc::unbounded_channel::<String>();
    let receive = Mutex::new(Some(receive));
    let fixture = serve(move |seen: &Request| {
        let path = seen.path();
        if path == "/api/games/export/_ids" {
            let lines: String = seen
                .body
                .split(',')
                .map(|id| match id {
                    "Game0001" => exported(id, "e4", "started"),
                    _ => exported(id, "d4 d5", "started"),
                })
                .collect();
            return Reply::Text(200, "application/x-ndjson", lines);
        }
        if path.ends_with("/add") {
            return Reply::Json(200, json!({ "ok": true }).to_string());
        }
        if path.starts_with("/api/stream/games/") {
            return match receive.lock().unwrap().take() {
                Some(receive) => Reply::Stream(receive),
                None => Reply::Hang,
            };
        }
        Reply::Json(404, "{}".into())
    })
    .await;
    let host = Arc::new(Recording::default());
    // Positions are read again after each change, not on a timer, in this test.
    let streams = GameStreams::with_refresh(
        service(&fixture.base, &host),
        host.clone(),
        Duration::from_secs(3600),
    );
    let session = streams.follow_boards(vec!["Game0001".into()]).unwrap();

    let stream = fixture
        .wait_for("the boards' stream", |seen| {
            seen.iter()
                .any(|seen| seen.path().starts_with("/api/stream/games/"))
        })
        .await
        .into_iter()
        .find(|seen| seen.path().starts_with("/api/stream/games/"))
        .unwrap();
    assert_eq!(stream.method, "POST");
    assert_eq!(stream.body, "Game0001");
    let stream_path = stream.path().to_string();
    assert!(
        stream_path.starts_with("/api/stream/games/kchess-"),
        "{stream_path}"
    );

    // Its position comes from the export: one game, its moves, no clocks or tags.
    until("the first board's position", || {
        updates(&host).last().is_some_and(|update| {
            update.games.len() == 1 && update.games[0].last_move.as_deref() == Some("e2e4")
        })
    })
    .await;
    let export = &fixture.to("/api/games/export/_ids")[0];
    assert_eq!(
        export.query_string(),
        "moves=true&tags=false&clocks=false&evals=false&opening=false"
    );
    assert_eq!(export.body, "Game0001");

    // Another game joins the open stream through `/add`, with the same stream id.
    streams
        .add_boards(session, vec!["Game0002".into(), "Game0001".into()])
        .await
        .unwrap();
    let add = &fixture.to(&format!("{stream_path}/add"))[0];
    assert_eq!(add.method, "POST");
    assert_eq!(
        add.body, "Game0002",
        "a game already shown is not sent again"
    );
    until("both boards", || {
        updates(&host).last().is_some_and(|update| {
            update.games.len() == 2
                && update
                    .games
                    .iter()
                    .any(|game| game.id == "Game0002" && game.last_move.as_deref() == Some("d7d5"))
        })
    })
    .await;
    assert!(
        fixture
            .to("/api/games/export/_ids")
            .iter()
            .any(|export| export.body == "Game0001,Game0002"),
        "both boards are read"
    );

    // The stream says when one ends, with its result.
    send.send(streamed(
        "Game0002",
        "alice",
        "bob",
        "resign",
        Some("black"),
    ))
    .unwrap();
    until("the result", || {
        updates(&host).last().is_some_and(|update| {
            update.games.iter().any(|game| {
                game.id == "Game0002"
                    && game.finished
                    && game.winner == Some(kchess_domain::color::Color::Black)
            })
        })
    })
    .await;
    assert!(
        updates(&host)
            .iter()
            .all(|update| update.session == session)
    );

    // Stopped, nothing more can be added.
    streams.stop(session);
    let closed = streams
        .add_boards(session, vec!["Game0003".into()])
        .await
        .unwrap_err();
    assert_eq!(closed.message, "These boards are no longer being watched.");
}
