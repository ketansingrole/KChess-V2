//! Broadcasts beyond watching one round, over local fixtures: the official list, a creator's
//! broadcasts, a tournament's players, a player's games and the team standings; a round's or a
//! tournament's games downloaded; every round followed in one feed; and the organiser's writes,
//! each sent as the account with exactly the fields Lichess's form names, or answered with
//! "reconnect" when the login cannot make it.

use crate::fixtures;
use crate::support::until;

use std::sync::{Arc, Mutex};

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, form_fields, lichess_service, serve};
use kchess_contracts::types::{
    BroadcastForm, BroadcastInfo, BroadcastRoundForm, BroadcastScope, BroadcastSource,
    BroadcastSourceKind, BroadcastVisibility, Reply as Outcome,
};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::watch::{
    BroadcastUpdate, Spectator, WatchFrame, WatchSink, WatchState, broadcast_games,
    broadcast_player_games, broadcast_players, broadcast_teams, create_broadcast,
    create_broadcast_round, my_broadcast_rounds, official_broadcasts, push_broadcast_round,
    reset_broadcast_round, update_broadcast, update_broadcast_round, user_broadcasts,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// A Lichess with Alice's login, or none.
fn service(base: &str, host: &Arc<Recording>, signed_in: bool) -> Arc<Lichess> {
    let tokens = if signed_in {
        MemoryTokens::with(&[("Alice", "Alice-token")])
    } else {
        MemoryTokens::with(&[])
    };
    lichess_service(base, host, MemoryStore::with_accounts(&[]), tokens)
}

fn json_value(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The official list asks for 30 broadcasts and shows each with the round on now, else the next.
#[tokio::test]
async fn the_official_list_shows_each_broadcasts_round_on_now_or_next() {
    let line = |id: &str, rounds: Value| {
        json!({ "tour": { "id": id, "name": format!("Tour {id}") }, "rounds": rounds }).to_string()
    };
    let body = [
        line(
            "tourAAAA",
            json!([
                { "id": "roundA01", "name": "Round 1", "finished": true },
                { "id": "roundA02", "name": "Round 2", "ongoing": true },
            ]),
        ),
        line(
            "tourBBBB",
            json!([
                { "id": "roundB01", "name": "Round 1", "finished": true },
                { "id": "roundB02", "name": "Round 2", "startsAt": 1_793_061_753_147i64 },
            ]),
        ),
    ]
    .join("\n");
    let fixture = serve(move |_| Reply::Text(200, "application/x-ndjson", body.clone())).await;
    let host = Arc::new(Recording::default());
    let list = official_broadcasts(&service(&fixture.base, &host, true))
        .await
        .unwrap();
    let seen = fixture.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].target, "/api/broadcast?nb=30");
    assert_eq!(seen[0].header("Authorization"), None);
    let shown: Vec<(String, Option<String>, String)> = list
        .iter()
        .map(|item| {
            (
                item.tour_id.clone(),
                item.round_id.clone(),
                json_value(&item.section).as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        vec![
            ("tourAAAA".into(), Some("roundA02".into()), "active".into()),
            (
                "tourBBBB".into(),
                Some("roundB02".into()),
                "upcoming".into()
            ),
        ]
    );
}

/// A creator's broadcasts come a page at a time, with how many pages there are.
#[tokio::test]
async fn a_creators_broadcasts_come_a_page_at_a_time() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "currentPage": 2,
                "maxPerPage": 24,
                "currentPageResults": [
                    { "tour": { "id": "g7Xg9kgZ", "name": "Bobby's Tournament",
                                "info": { "players": "Bobby, Carol" } } }
                ],
                "nbPages": 3,
            })
            .to_string(),
        )
    })
    .await;
    let host = Arc::new(Recording::default());
    let page = user_broadcasts(&service(&fixture.base, &host, false), "Bobby", 2)
        .await
        .unwrap();
    let seen = fixture.requests();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("GET", "/api/broadcast/by/Bobby?page=2")
    );
    assert_eq!((page.page, page.pages), (2, 3));
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].tour_id, "g7Xg9kgZ");
    assert_eq!(page.items[0].players.as_deref(), Some("Bobby, Carol"));
    assert_eq!(page.items[0].round_id, None);
}

/// A tournament's players, a player's games and the team standings, each from its own page and
/// read as JSON; a player is found by their FIDE id, or else by their name.
#[tokio::test]
async fn a_tournaments_players_a_players_games_and_its_teams() {
    let fixture = serve(|seen| match seen.path() {
        "/broadcast/tourAAAA/players" => Reply::Json(
            200,
            json!([
                { "name": "Player 1", "fideId": 123, "fed": "NOR", "rating": 2800,
                  "title": "GM", "score": 2.5, "played": 3, "rank": 1 },
                { "name": "Player 3", "played": 0, "rank": 3 },
            ])
            .to_string(),
        ),
        "/broadcast/tourAAAA/players/123" => Reply::Json(
            200,
            json!({
                "name": "Player 1", "fideId": 123, "played": 1, "rank": 1,
                "games": [
                    { "round": "4O3WIBf0", "id": "EMXEn9YN",
                      "opponent": { "name": "Player 2", "fideId": 456 },
                      "color": "white", "points": "1/2", "ratingDiff": -3 },
                    { "round": "4O3WIBf1", "id": "EMXEn9Y2",
                      "opponent": { "name": "Player 4" }, "color": "black", "ongoing": true },
                ],
            })
            .to_string(),
        ),
        "/broadcast/tourAAAA/teams/standings" => Reply::Json(
            200,
            json!([
                { "name": "SC Viernheim", "mp": 30, "gp": 81.5, "averageRating": 2626,
                  "matches": [{ "roundId": "SY7G4X9F" }, { "roundId": "20EKKqrN" }] },
            ])
            .to_string(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = service(&fixture.base, &host, true);
    let players = broadcast_players(&lichess, "tourAAAA").await.unwrap();
    assert_eq!(
        json_value(&players),
        json!([
            { "id": "123", "name": "Player 1", "title": "GM", "rating": 2800, "fideId": 123,
              "federation": "NOR", "score": 2.5, "played": 3, "rank": 1 },
            { "id": "Player 3", "name": "Player 3", "played": 0, "rank": 3 },
        ])
    );
    let detail = broadcast_player_games(&lichess, "tourAAAA", "123")
        .await
        .unwrap();
    assert_eq!(
        json_value(&detail.games),
        json!([
            { "roundId": "4O3WIBf0", "gameId": "EMXEn9YN",
              "opponent": { "id": "456", "name": "Player 2", "fideId": 456 },
              "color": "white", "points": "1/2", "ratingDiff": -3, "ongoing": false },
            { "roundId": "4O3WIBf1", "gameId": "EMXEn9Y2",
              "opponent": { "id": "Player 4", "name": "Player 4" },
              "color": "black", "ongoing": true },
        ])
    );
    assert_eq!(detail.player.name, "Player 1");
    let teams = broadcast_teams(&lichess, "tourAAAA").await.unwrap();
    assert_eq!(
        json_value(&teams),
        json!([{ "name": "SC Viernheim", "matchPoints": 30.0, "gamePoints": 81.5,
                 "averageRating": 2626, "matches": 2 }])
    );
    for seen in fixture.requests() {
        assert_eq!(seen.method, "GET");
        assert_eq!(
            seen.header("Accept"),
            Some("application/json"),
            "{}",
            seen.target
        );
        assert_eq!(seen.header("Authorization"), None, "{}", seen.target);
    }
}

/// The rounds the account is a member of, as the account, with the ones it may change marked.
#[tokio::test]
async fn the_accounts_rounds_are_read_as_the_account() {
    let fixture = serve(|_| {
        let line = |round: &str, writeable: bool, finished_at: Option<i64>| {
            json!({
                "round": { "id": round, "name": "Final Round", "ongoing": false,
                           "finishedAt": finished_at, "startsAt": 1_793_058_153_233i64 },
                "tour": { "id": "EUHb3ssn", "name": "Knight Invitational" },
                "study": { "writeable": writeable },
            })
            .to_string()
        };
        Reply::Text(
            200,
            "application/x-ndjson",
            [
                line("4O3WIBf0", true, None),
                line("4O3WIBf1", false, Some(1_793_058_200_000)),
            ]
            .join("\n"),
        )
    })
    .await;
    let host = Arc::new(Recording::default());
    let rounds = my_broadcast_rounds(&service(&fixture.base, &host, true), "Alice")
        .await
        .unwrap();
    let seen = fixture.requests();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("GET", "/api/broadcast/my-rounds?nb=100")
    );
    assert_eq!(seen[0].header("Authorization"), Some("Bearer Alice-token"));
    let Outcome::Done(rounds) = rounds else {
        panic!("the rounds are read")
    };
    assert_eq!(
        json_value(&rounds),
        json!([
            { "tourId": "EUHb3ssn", "tourName": "Knight Invitational", "roundId": "4O3WIBf0",
              "roundName": "Final Round", "writeable": true, "ongoing": false, "finished": false,
              "startsAt": 1_793_058_153_233i64 },
            { "tourId": "EUHb3ssn", "tourName": "Knight Invitational", "roundId": "4O3WIBf1",
              "roundName": "Final Round", "writeable": false, "ongoing": false, "finished": true,
              "startsAt": 1_793_058_153_233i64 },
        ])
    );
}

fn tour_form() -> BroadcastForm {
    BroadcastForm {
        name: "Club Open".into(),
        info: BroadcastInfo {
            format: Some("5-round Swiss".into()),
            location: Some("Oslo".into()),
            fide_time_control: Some("standard".into()),
            ..BroadcastInfo::default()
        },
        description: None,
        show_scores: true,
        show_rating_diffs: false,
        team_table: false,
        visibility: BroadcastVisibility::Unlisted,
    }
}

/// The tournament form as Lichess's form names it: every flag and the description, and only the
/// info lines that have text (Lichess refuses an empty address).
fn tour_fields() -> Vec<(String, String)> {
    [
        ("name", "Club Open"),
        ("info.format", "5-round Swiss"),
        ("info.fideTC", "standard"),
        ("info.location", "Oslo"),
        ("markdown", ""),
        ("showScores", "true"),
        ("showRatingDiffs", "false"),
        ("teamTable", "false"),
        ("visibility", "unlisted"),
    ]
    .iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect()
}

/// A tournament is created and changed as the account, with the whole form each time; a change
/// Lichess does not confirm is a failure, not a quiet success.
#[tokio::test]
async fn a_tournament_is_created_and_changed_with_the_whole_form() {
    let fixture = serve(|seen| match seen.path() {
        "/broadcast/new" => Reply::Json(
            200,
            json!({
                "tour": { "id": "EUHb3ssn", "name": "Club Open",
                          "info": { "format": "5-round Swiss", "location": "Oslo" } },
                "rounds": [],
            })
            .to_string(),
        ),
        "/broadcast/EUHb3ssn/edit" => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Json(200, json!({}).to_string()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = service(&fixture.base, &host, true);
    let created = create_broadcast(&lichess, "Alice", &tour_form())
        .await
        .unwrap();
    let Outcome::Done(created) = created else {
        panic!("the tournament is created")
    };
    assert_eq!(created.id, "EUHb3ssn");
    assert_eq!(created.info.location.as_deref(), Some("Oslo"));
    let changed = update_broadcast(&lichess, "Alice", "EUHb3ssn", &tour_form())
        .await
        .unwrap();
    assert!(matches!(changed, Outcome::Done(true)));
    // A change Lichess answers without `ok` was not saved.
    let refused = update_broadcast(&lichess, "Alice", "OtherTur", &tour_form())
        .await
        .unwrap_err();
    assert_eq!(refused.message, "Lichess did not save the broadcast.");
    let seen = fixture.requests();
    let sent: Vec<(&str, &str)> = seen
        .iter()
        .map(|seen| (seen.method.as_str(), seen.target.as_str()))
        .collect();
    assert_eq!(
        sent,
        vec![
            ("POST", "/broadcast/new"),
            ("POST", "/broadcast/EUHb3ssn/edit"),
            ("POST", "/broadcast/OtherTur/edit"),
        ]
    );
    for seen in &seen {
        assert_eq!(seen.header("Authorization"), Some("Bearer Alice-token"));
        assert_eq!(form_fields(&seen.body), tour_fields(), "{}", seen.target);
    }
}

/// A round is added with its source, start and delay; an edit sends only what it names and asks
/// Lichess to keep the rest (`patch`); a reset is a bare POST.
#[tokio::test]
async fn rounds_are_added_changed_and_reset_as_the_account() {
    let round = json!({
        "round": { "id": "4O3WIBf0", "name": "Round 1", "ongoing": false,
                   "startsAt": 1_793_058_153_233i64 },
        "tour": { "id": "EUHb3ssn", "name": "Club Open" },
        "study": { "writeable": true },
    })
    .to_string();
    let fixture = serve(move |seen| match seen.path() {
        "/api/broadcast/round/4O3WIBf0/reset" => {
            Reply::Json(200, json!({ "ok": true }).to_string())
        }
        _ => Reply::Json(200, round.clone()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = service(&fixture.base, &host, true);
    let added = create_broadcast_round(
        &lichess,
        "Alice",
        "EUHb3ssn",
        &BroadcastRoundForm {
            name: "Round 1".into(),
            source: Some(BroadcastSource {
                kind: BroadcastSourceKind::Ids,
                value: "abcdEFGH ijklMNOP".into(),
            }),
            starts_at: Some(1_793_058_153_233),
            delay: Some(60),
        },
    )
    .await
    .unwrap();
    let Outcome::Done(added) = added else {
        panic!("the round is added")
    };
    assert_eq!(
        (added.id.as_str(), added.name.as_str()),
        ("4O3WIBf0", "Round 1")
    );
    let pushed_source = BroadcastRoundForm {
        name: "Round one".into(),
        source: Some(BroadcastSource {
            kind: BroadcastSourceKind::Push,
            value: String::new(),
        }),
        starts_at: None,
        delay: None,
    };
    update_broadcast_round(&lichess, "Alice", "4O3WIBf0", &pushed_source)
        .await
        .unwrap();
    let reset = reset_broadcast_round(&lichess, "Alice", "4O3WIBf0")
        .await
        .unwrap();
    assert!(matches!(reset, Outcome::Done(true)));
    let seen = fixture.requests();
    let sent: Vec<(&str, &str)> = seen
        .iter()
        .map(|seen| (seen.method.as_str(), seen.target.as_str()))
        .collect();
    assert_eq!(
        sent,
        vec![
            ("POST", "/broadcast/EUHb3ssn/new"),
            ("POST", "/broadcast/round/4O3WIBf0/edit?patch=true"),
            ("POST", "/api/broadcast/round/4O3WIBf0/reset"),
        ]
    );
    let fields = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    };
    assert_eq!(
        form_fields(&seen[0].body),
        fields(&[
            ("name", "Round 1"),
            ("syncSource", "ids"),
            ("syncIds", "abcdEFGH ijklMNOP"),
            ("startsAt", "1793058153233"),
            ("delay", "60"),
        ])
    );
    assert_eq!(
        form_fields(&seen[1].body),
        fields(&[("name", "Round one"), ("syncSource", "push")])
    );
    assert_eq!(seen[2].body, "");
    for seen in &seen {
        assert_eq!(seen.header("Authorization"), Some("Bearer Alice-token"));
    }
}

/// Games pushed to a round go as the PGN itself; the answer counts the games Lichess took and
/// says why it refused any.
#[tokio::test]
async fn pushed_games_go_as_pgn_and_the_answer_counts_them() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "games": [
                    { "tags": { "White": "Player 1" }, "moves": 2 },
                    { "tags": { "White": "Player 3" }, "error": "Invalid move 3. Kx9" },
                ],
            })
            .to_string(),
        )
    })
    .await;
    let host = Arc::new(Recording::default());
    let pgn = "[White \"Player 1\"]\n\n1. e4 e5 *\n\n[White \"Player 3\"]\n\n1. d4 *\n";
    let pushed = push_broadcast_round(
        &service(&fixture.base, &host, true),
        "Alice",
        "4O3WIBf0",
        pgn,
    )
    .await
    .unwrap();
    let Outcome::Done(pushed) = pushed else {
        panic!("the games are pushed")
    };
    assert_eq!(
        json_value(&pushed),
        json!({ "games": 1, "errors": ["Invalid move 3. Kx9"] })
    );
    let seen = fixture.requests();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("POST", "/api/broadcast/round/4O3WIBf0/push")
    );
    assert_eq!(seen[0].body, pgn);
    assert_eq!(seen[0].header("Authorization"), Some("Bearer Alice-token"));
    // The PGN is never written to the log.
    assert!(!host.logged().contains("Player 3"));
}

/// Every organiser call answers "reconnect" when the account has no login here, without asking
/// Lichess; and when Lichess refuses the login for lacking the broadcast permission.
#[tokio::test]
async fn organiser_calls_ask_to_reconnect_without_a_login_that_can_make_them() {
    let fixture =
        serve(|_| Reply::Json(403, json!({ "error": "Missing scope" }).to_string())).await;
    let host = Arc::new(Recording::default());
    let round = BroadcastRoundForm {
        name: "Round 1".into(),
        source: None,
        starts_at: None,
        delay: None,
    };
    for signed_in in [false, true] {
        let lichess = service(&fixture.base, &host, signed_in);
        let before = fixture.requests().len();
        let answers = vec![
            json_value(&my_broadcast_rounds(&lichess, "Alice").await.unwrap()),
            json_value(
                &create_broadcast(&lichess, "Alice", &tour_form())
                    .await
                    .unwrap(),
            ),
            json_value(
                &update_broadcast(&lichess, "Alice", "EUHb3ssn", &tour_form())
                    .await
                    .unwrap(),
            ),
            json_value(
                &create_broadcast_round(&lichess, "Alice", "EUHb3ssn", &round)
                    .await
                    .unwrap(),
            ),
            json_value(
                &update_broadcast_round(&lichess, "Alice", "4O3WIBf0", &round)
                    .await
                    .unwrap(),
            ),
            json_value(
                &reset_broadcast_round(&lichess, "Alice", "4O3WIBf0")
                    .await
                    .unwrap(),
            ),
            json_value(
                &push_broadcast_round(&lichess, "Alice", "4O3WIBf0", "1. e4 *")
                    .await
                    .unwrap(),
            ),
        ];
        let reconnect = json_value(&Outcome::<bool>::NeedsReconnect);
        for answer in &answers {
            assert_eq!(answer, &reconnect, "signed in: {signed_in}");
        }
        let sent = fixture.requests().len() - before;
        // Each call asked Lichess once with a login, and never without one or again.
        assert_eq!(sent, if signed_in { answers.len() } else { 0 });
    }
}

/// A round's or a whole tournament's games are downloaded as PGN with their clocks and comments,
/// handed on as they arrive.
#[tokio::test]
async fn a_rounds_or_a_tournaments_games_are_downloaded_as_pgn() {
    let fixture = serve(|seen| {
        Reply::Text(
            200,
            "application/x-chess-pgn",
            format!("[Event \"{}\"]\n\n1. e4 *\n\n\n", seen.path()),
        )
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = service(&fixture.base, &host, false);
    let cancel = CancellationToken::new();
    let mut texts = Vec::new();
    for (scope, id) in [
        (BroadcastScope::Round, "4O3WIBf0"),
        (BroadcastScope::Tour, "EUHb3ssn"),
    ] {
        let mut text = String::new();
        broadcast_games(&lichess, scope, id, &cancel, &mut |chunk| {
            text.push_str(chunk);
            Ok(())
        })
        .await
        .unwrap();
        texts.push(text);
    }
    let targets: Vec<String> = fixture
        .requests()
        .iter()
        .map(|seen| format!("{} {}", seen.method, seen.target))
        .collect();
    assert_eq!(
        targets,
        vec![
            "GET /api/broadcast/round/4O3WIBf0.pgn?clocks=true&comments=true",
            "GET /api/broadcast/EUHb3ssn.pgn?clocks=true&comments=true",
        ]
    );
    assert!(texts[0].contains("/api/broadcast/round/4O3WIBf0.pgn"));
    assert!(texts[1].contains("/api/broadcast/EUHb3ssn.pgn"));
}

#[derive(Default)]
struct Sink {
    broadcasts: Mutex<Vec<BroadcastUpdate>>,
}

impl WatchSink for Sink {
    fn frame(&self, _: WatchFrame) {}

    fn state(&self, _: WatchState) {}

    fn broadcast(&self, update: BroadcastUpdate) {
        self.broadcasts.lock().unwrap().push(update);
    }
}

fn board(round: &str, game: &str, white: &str) -> String {
    format!(
        "[Event \"Open\"]\n[White \"{white}\"]\n[Black \"Rival\"]\n[Result \"*\"]\n\
         [BroadcastURL \"https://lichess.org/broadcast/open/round/{round}\"]\n\
         [GameURL \"https://lichess.org/broadcast/open/round/{round}/{game}\"]\n\n1. e4 e5 *"
    )
}

/// One feed of a whole tournament reports each game under the round its `BroadcastURL` names,
/// one update per round; a grouped tournament follows its group's feed.
#[tokio::test]
async fn following_every_round_reports_each_game_under_its_round() {
    let (chunks_tx, chunks_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mut chunks = Some(chunks_rx);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/broadcast/tour/EUHb3ssn.pgn" => match chunks.take() {
            Some(open) => Reply::StreamText(200, "application/x-chess-pgn", open),
            None => Reply::Hang,
        },
        _ => Reply::Hang,
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host, false),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    let session = spectator.watch_tour("EUHb3ssn", None);
    chunks_tx
        .send(format!(
            "{}\n\n\n{}\n\n\n{}\n\n\n",
            board("round001", "gameAAAA", "Alpha"),
            board("round002", "gameBBBB", "Gamma"),
            board("round001", "gameCCCC", "Delta"),
        ))
        .expect("the feed is open");
    until("both rounds' updates", || {
        sink.broadcasts.lock().unwrap().len() == 2
    })
    .await;
    let updates: Vec<(u64, String, Vec<String>)> = sink
        .broadcasts
        .lock()
        .unwrap()
        .iter()
        .map(|update| {
            (
                update.session,
                update.round_id.clone(),
                update
                    .games
                    .iter()
                    .map(|game| game.white.name.clone())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        updates,
        vec![
            (
                session,
                "round001".into(),
                vec!["Alpha".into(), "Delta".into()]
            ),
            (session, "round002".into(), vec!["Gamma".into()]),
        ]
    );
    spectator.watch_tour("EUHb3ssn", Some("groupAAA"));
    fixture
        .requested("/api/stream/broadcast/group/groupAAA.pgn", 1)
        .await;
    spectator.stop();
}
