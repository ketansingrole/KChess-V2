//! Tournaments over local fixtures: the timeline's listing and its order, arena
//! creation as the chosen account, the reconnect answer for a login without the permission, the
//! signed-in team lookup with its short explanation, and an arena's featured game, duels, podium
//! and totals; a finished arena's results, a team battle's teams, a player's arenas, the
//! organiser's writes (edit, end, team battle, Swiss events), a Swiss report file, an event's
//! games, and the arenas of the account's teams.

use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, capabilities_for, http_client, ndjson, serve,
};
use kchess_contracts::Variant;
use kchess_contracts::types::NewSwiss;
use kchess_contracts::types::{TournamentStatus, TournamentSystem};
use kchess_core_base::host::Host;
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore, Reply as Outcome};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::tournaments::{
    NewArena, arena_extras, arena_form, create_swiss, create_tournament, created_tournaments,
    played_tournaments, schedule_swiss_round, swiss_trf, terminate_tournament, tournament,
    tournament_games, tournament_results, tournament_teams, tournaments, update_swiss,
    update_team_battle, update_tournament,
};
use kchess_domain::color::Color;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn lichess(base: &str, host: &Arc<Recording>, tokens: Arc<MemoryTokens>) -> Lichess {
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, policy);
    Lichess::new(
        client,
        capabilities_for(host),
        MemoryStore::with_accounts(&[]) as Arc<dyn LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    )
}

/// An arena as Lichess lists it.
fn arena(overrides: Value) -> Value {
    let mut arena = json!({
        "id": "Abcd1234",
        "fullName": "≤1700 Rapid Arena",
        "status": 10,
        "variant": { "key": "standard", "name": "Standard" },
        "rated": true,
        "clock": { "limit": 600, "increment": 0 },
        "minutes": 57,
        "nbPlayers": 12,
        "startsAt": 1_791_259_200_000i64,
        "finishesAt": 1_791_262_620_000i64,
        "perf": { "key": "rapid" },
        "schedule": { "freq": "hourly", "speed": "rapid" },
        "maxRating": { "rating": 1700 }
    });
    for (key, value) in overrides.as_object().cloned().unwrap_or_default() {
        arena[key] = value;
    }
    arena
}

#[tokio::test]
async fn lists_running_upcoming_and_finished_arenas_with_what_the_timeline_groups_them_by() {
    let fixture = serve(|seen| match seen.path() {
        "/api/tournament" => Reply::Json(
            200,
            json!({
                "started": [arena(json!({ "id": "Started1", "status": 20 }))],
                "created": [arena(json!({}))],
                "finished": [arena(json!({ "id": "Finish01", "status": 30, "maxRating": null, "schedule": null }))],
            })
            .to_string(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(&fixture.base, &host, Arc::new(MemoryTokens::default()));
    let list = tournaments(&lichess, "").await.unwrap();
    crate::support::wire::assert_wire("tournaments.arenas", &list);
    let listed: Vec<(&str, &str)> = list
        .arenas
        .iter()
        .map(|t| (t.id.as_str(), t.status.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("Started1", "started"),
            ("Abcd1234", "created"),
            ("Finish01", "finished")
        ]
    );
    let created = serde_json::to_value(&list.arenas[1]).unwrap();
    assert_eq!(created["perf"], "rapid");
    assert_eq!(created["freq"], "hourly");
    assert_eq!(created["maxRating"], 1700);
    let finished = serde_json::to_value(&list.arenas[2]).unwrap();
    assert!(finished.get("freq").is_none());
    assert!(finished.get("maxRating").is_none());
    assert!(list.problems.is_empty());
}

#[tokio::test]
async fn reads_an_arenas_top_game_games_in_progress_podium_and_totals() {
    let extras = arena_extras(&json!({
        "featured": {
            "id": "ShLmo1Hs",
            "fen": "8/5rpp/4R3/6KP/3k4/5qP1/8/8 w",
            "orientation": "black",
            "lastMove": "d1f3",
            "white": { "name": "weaky_player", "rating": 2482, "rank": 3 },
            "black": { "name": "Coach13", "rating": 2868, "rank": 1 },
            "c": { "white": 4, "black": 10 }
        },
        "duels": [{
            "id": "ShLmo1Hs",
            "p": [
                { "n": "weaky_player", "r": 2482, "k": 3 },
                { "n": "Coach13", "r": 2868, "k": 1 }
            ]
        }],
        "podium": [{ "name": "agill47", "rank": 1, "rating": 1262, "score": 8, "performance": 1637 }],
        "stats": {
            "games": 8,
            "moves": 378,
            "whiteWins": 3,
            "blackWins": 5,
            "draws": 0,
            "berserks": 0,
            "averageRating": 1132
        }
    }));
    crate::support::wire::assert_wire("tournament.arena-extras", &extras);
    let featured = extras.featured.expect("featured game");
    assert_eq!(featured.fen, "8/5rpp/4R3/6KP/3k4/5qP1/8/8 w - - 0 1");
    assert_eq!(featured.orientation, Color::Black);
    assert_eq!(featured.black.name, "Coach13");
    assert_eq!(featured.black.rank, Some(serde_json::Number::from(1)));
    let clocks = featured.clocks.expect("clocks");
    assert_eq!(clocks.white, serde_json::Number::from(4));
    assert_eq!(clocks.black, serde_json::Number::from(10));
    let duels = extras.duels.expect("duels");
    assert_eq!(duels.len(), 1);
    assert_eq!(duels[0].id, "ShLmo1Hs");
    assert_eq!(duels[0].white.name, "weaky_player");
    assert_eq!(duels[0].black.rank, Some(serde_json::Number::from(1)));
    let podium = extras.podium.expect("podium");
    assert_eq!(podium[0].name, "agill47");
    assert_eq!(podium[0].performance, Some(serde_json::Number::from(1637)));
    let stats = extras.stats.expect("stats");
    assert_eq!(stats.games, serde_json::Number::from(8));
    assert_eq!(stats.black_wins, serde_json::Number::from(5));
    // Nothing readable: no extras rather than a broken event page.
    let nothing = arena_extras(&json!({ "duels": [{ "id": 1 }] }));
    assert_eq!(nothing, Default::default());
}

/// `swiss()`: a Swiss event as Lichess sends it, in a team's list or on its own.
fn swiss(id: &str, status: &str) -> Value {
    json!({
        "id": id,
        "name": format!("Swiss {id}"),
        "status": status,
        "variant": "standard",
        "rated": true,
        "clock": { "limit": 900, "increment": 10 },
        "round": 2,
        "nbRounds": 7,
        "nbPlayers": 30,
        "startsAt": "2026-11-01T18:00:00Z",
        "nextRound": { "in": 120 },
        "verdicts": { "accepted": false, "list": [{ "condition": "Team member", "verdict": "ok" }] }
    })
}

/// The fields of a form a request posted.
fn form_of(seen: &fixtures::Request) -> Vec<(String, String)> {
    reqwest::Url::parse(&format!("http://x/?{}", seen.body))
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn club_swiss() -> NewSwiss {
    NewSwiss {
        name: Some("Club Swiss".into()),
        clock_limit: 600,
        clock_increment: 5,
        nb_rounds: 7,
        starts_at: Some(1_793_556_000_000),
        round_interval: Some(99_999_999),
        variant: Variant::Standard,
        rated: true,
        password: None,
        description: Some("Thursdays".into()),
    }
}

