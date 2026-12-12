use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::account;
use super::studies::{STUDY, STUDY_CHAPTER, STUDY_PGN, VARIANT_STUDY};
use super::{Handle, ndjson_lines, now_ms, pgn, reply};

pub(super) fn public_events(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    match (request.method.as_str(), request.path()) {
        ("GET", "/api/bot/online") => {
            return Some(ndjson_lines(
                out,
                &[
                    json!({ "id": "maia1", "username": "maia1", "title": "BOT",
                            "perfs": { "blitz": { "rating": 1342 }, "rapid": { "rating": 1560 },
                                       "classical": { "rating": 1693 } } }),
                    json!({ "id": "e2ebot", "username": "E2eBot", "title": "BOT",
                            "perfs": { "rapid": { "rating": 2100 } } }),
                ],
            ));
        }
        ("GET", path) if path == format!("/api/tournament/{ARENA}") => {
            return Some(reply(
                out,
                &json!({
                    "id": ARENA,
                    "fullName": "KChess Rapid Arena",
                    "clock": { "limit": 600, "increment": 0 },
                    "minutes": 60,
                    "nbPlayers": 3,
                    "secondsToStart": 300,
                    "standing": { "page": 1, "players": [] },
                }),
            ));
        }
        ("GET", path)
            if path == format!("/api/study/{STUDY}/{STUDY_CHAPTER}.pgn")
                || path == format!("/api/study/{STUDY}.pgn") =>
        {
            return Some(pgn(out, STUDY_PGN));
        }
        ("GET", path) if path == format!("/api/study/{VARIANT_STUDY}.pgn") => {
            return Some(pgn(
                out,
                "[Event \"Drops\"]\n[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 *\n\n\n",
            ));
        }
        ("POST", "/api/games/export/_ids") => return Some(pgn(out, "")),
        _ => {}
    }
    None
}

fn login_owner(stand: &super::Stand, token: &str) -> Option<String> {
    let code = token.strip_prefix("lip_e2e_")?;
    let sessions = kchess_host::lock(&stand.sessions);
    let owner = sessions.get(code)?.lock().username.clone();
    Some(owner)
}

fn form_value(body: &str, name: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| {
            value
                .replace("%3A", ":")
                .replace("%2C", ",")
                .replace("%7B", "{")
                .replace("%7D", "}")
        })
    })
}

fn paired_players(stand: &super::Stand, body: &str) -> Vec<(String, String)> {
    form_value(body, "players")
        .unwrap_or_default()
        .split(',')
        .filter_map(|pair| {
            let (white, black) = pair.split_once(':')?;
            Some((
                login_owner(stand, white).unwrap_or_default().to_lowercase(),
                login_owner(stand, black).unwrap_or_default().to_lowercase(),
            ))
        })
        .collect()
}

pub(super) fn bulk_pairings(
    stand: &super::Stand,
    out: &mut TcpStream,
    request: &Request,
    session: &Handle,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    if let Some(game) = path
        .strip_prefix("/api/challenge/")
        .and_then(|rest| rest.strip_suffix("/start-clocks"))
    {
        let players: Vec<String> = ["token1", "token2"]
            .iter()
            .filter_map(|name| login_owner(stand, &request.query(name)?))
            .collect();
        session
            .lock()
            .writes
            .push(format!("POST {game} start-clocks {}", players.join(" ")));
        return Some(reply(out, &json!({ "ok": true })));
    }
    let rest = path.strip_prefix("/api/bulk-pairing")?;
    let players = paired_players(stand, &request.body);
    let mut session = session.lock();
    let answer = match (request.method.as_str(), rest) {
        ("GET", "") => reply(out, &json!({ "bulks": session.bulks })),
        ("POST", "") => {
            let body = &request.body;
            let now = now_ms() as i64;
            let pair_at = form_value(body, "pairAt").and_then(|at| at.parse::<i64>().ok());
            let games: Vec<Value> = players
                .iter()
                .enumerate()
                .map(|(index, (white, black))| {
                    json!({ "id": format!("kcBulkG{index}"), "white": white, "black": black })
                })
                .collect();
            let limit = form_value(body, "clock.limit").and_then(|v| v.parse::<u32>().ok());
            let increment = form_value(body, "clock.increment").and_then(|v| v.parse::<u32>().ok());
            let bulk = json!({
                "id": format!("Bulk{:04}", session.bulks.len() + 1),
                "games": games,
                "variant": form_value(body, "variant").unwrap_or_else(|| "standard".into()),
                "clock": { "limit": limit.unwrap_or(0), "increment": increment.unwrap_or(0) },
                "rated": form_value(body, "rated").as_deref() == Some("true"),
                "pairAt": pair_at.unwrap_or(now),
                "pairedAt": if pair_at.is_some() { Value::Null } else { json!(now) },
                "startClocksAt": form_value(body, "startClocksAt").and_then(|at| at.parse::<i64>().ok()),
                "scheduledAt": now,
            });
            session.bulks.push(bulk.clone());
            session
                .writes
                .push(format!("POST /api/bulk-pairing {body}"));
            reply(out, &bulk)
        }
        ("DELETE", id) => {
            let id = id.trim_start_matches('/').to_string();
            session.bulks.retain(|bulk| bulk["id"] != id.as_str());
            session
                .writes
                .push(format!("DELETE /api/bulk-pairing/{id}"));
            reply(out, &json!({ "ok": true }))
        }
        ("POST", id) if id.ends_with("/start-clocks") => {
            session.writes.push(format!("POST /api/bulk-pairing{id}"));
            reply(out, &json!({ "ok": true }))
        }
        ("GET", id) if id.ends_with("/games") => pgn(
            out,
            "[Event \"Bulk\"]\n[White \"tester\"]\n[Black \"second\"]\n[Result \"*\"]\n\n1. e4 e5 *\n",
        ),
        _ => return None,
    };
    Some(answer)
}

pub const ARENA: &str = "kcArena1";

pub(super) fn organiser_write(
    session: &Handle,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let organised = path.starts_with(&format!("/api/tournament/{BATTLE}"))
        || path.starts_with(&format!("/api/tournament/team-battle/{BATTLE}"))
        || path.starts_with(&format!("/api/swiss/{SWISS}/"))
        || path == "/api/swiss/new/kc-club";
    if request.method != "POST" || !organised {
        return None;
    }
    session
        .lock()
        .writes
        .push(format!("POST {path} {}", request.body));
    Some(
        if path.ends_with("/terminate") || path.ends_with("/schedule-next-round") {
            reply(out, &json!({ "ok": true }))
        } else if path.starts_with("/api/swiss/") {
            reply(out, &swiss_event())
        } else {
            reply(out, &battle())
        },
    )
}

pub(super) fn tournament_public(
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    Some(match (request.method.as_str(), request.path()) {
        ("GET", path) if path == format!("/api/tournament/{DONE_ARENA}") => {
            reply(out, &done_arena())
        }
        ("GET", path) if path == format!("/api/tournament/{DONE_ARENA}/results") => {
            let asked: usize = request
                .query("nb")
                .and_then(|nb| nb.parse().ok())
                .unwrap_or(10);
            let rows: Vec<Value> = (1..=30usize.min(asked))
                .map(|rank| {
                    json!({ "rank": rank, "score": 40 - rank, "rating": 2000 - rank,
                            "username": format!("Finisher{rank}"), "performance": 2100 - rank })
                })
                .collect();
            ndjson_lines(out, &rows)
        }
        ("GET", path)
            if path == format!("/api/tournament/{DONE_ARENA}/games")
                || path == format!("/api/swiss/{SWISS}/games") =>
        {
            pgn(out, EVENT_GAMES)
        }
        ("GET", path) if path == format!("/api/tournament/{BATTLE}") => reply(out, &battle()),
        ("GET", path) if path == format!("/api/tournament/{BATTLE}/teams") => reply(
            out,
            &json!({ "id": BATTLE, "teams": [
                    { "rank": 1, "id": "kc-club", "score": 12, "players": [
                        { "user": { "name": "Clubber", "id": "clubber" }, "score": 7 },
                    ] },
                    { "rank": 2, "id": "kc-rivals", "score": 5, "players": [] },
                ] }),
        ),
        ("GET", path) if path == format!("/api/swiss/{SWISS}") => reply(out, &swiss_event()),
        ("GET", path) if path == format!("/api/swiss/{SWISS}/results") => ndjson_lines(
            out,
            &[json!({ "rank": 1, "username": "Tester", "rating": 1800, "points": 1 })],
        ),
        ("GET", path) if path == format!("/swiss/{SWISS}.trf") => {
            kchess_testkit::respond(out, 200, "text/plain", SWISS_TRF.as_bytes())
        }
        ("GET", path) if path == format!("/api/user/{ORGANISER}") => {
            reply(out, &account(ORGANISER))
        }
        ("GET", path) if path == format!("/api/user/{ORGANISER}/tournament/played") => {
            let mut played = done_arena_listed();
            played["fullName"] = json!("Played Arena");
            ndjson_lines(
                out,
                &[json!({ "tournament": played,
                          "player": { "rank": 4, "score": 21, "games": 9, "performance": 1990 } })],
            )
        }
        ("GET", path) if path == format!("/api/user/{ORGANISER}/tournament/created") => {
            let mut made = done_arena_listed();
            made["fullName"] = json!("Organised Arena");
            ndjson_lines(out, &[made])
        }
        _ => return None,
    })
}

pub const DONE_ARENA: &str = "kcDoneA1";
pub const BATTLE: &str = "kcBattle";
pub const SWISS: &str = "kcSwiss1";
pub const ORGANISER: &str = "Orla";
pub const SWISS_TRF: &str =
    "012 KChess Club Swiss\n001    1 m    Tester                            1800\n";
const EVENT_GAMES: &str = "[Event \"Club Arena\"]\n[White \"Finisher1\"]\n[Black \"Finisher2\"]\n\
[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 1-0\n\n[Event \"Club Arena\"]\n[White \"Finisher3\"]\n\
[Black \"Finisher1\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1\n\n";

fn done_arena() -> Value {
    json!({
        "id": DONE_ARENA,
        "fullName": "Finished Club Arena",
        "clock": { "limit": 600, "increment": 0 },
        "variant": "standard",
        "rated": true,
        "minutes": 60,
        "nbPlayers": 30,
        "isFinished": true,
        "createdBy": "someone",
        "startsAt": "2026-11-01T18:00:00Z",
        "standing": { "page": 1, "players": [] },
    })
}

pub(super) fn done_arena_listed() -> Value {
    json!({
        "id": DONE_ARENA,
        "fullName": "Finished Club Arena",
        "status": 30,
        "variant": { "key": "standard", "name": "Standard" },
        "rated": true,
        "clock": { "limit": 600, "increment": 0 },
        "minutes": 60,
        "nbPlayers": 30,
        "startsAt": 1_793_556_000_000i64,
        "finishesAt": 1_793_559_600_000i64,
        "perf": { "key": "rapid" },
    })
}

fn battle() -> Value {
    json!({
        "id": BATTLE,
        "fullName": "Club Battle Arena",
        "clock": { "limit": 600, "increment": 0 },
        "variant": "standard",
        "rated": true,
        "minutes": 60,
        "nbPlayers": 2,
        "secondsToStart": 3600,
        "createdBy": "tester",
        "startsAt": "2030-01-01T18:00:00Z",
        "teamBattle": {
            "teams": { "kc-club": ["KChess Club", null], "kc-rivals": ["Rivals", "nature.leaf"] },
            "nbLeaders": 5,
            "joinWith": ["kc-club", "kc-rivals"],
        },
        "standing": { "page": 1, "players": [] },
    })
}

fn swiss_event() -> Value {
    json!({
        "id": SWISS,
        "name": "KChess Club Swiss",
        "status": "started",
        "variant": "standard",
        "rated": true,
        "clock": { "limit": 600, "increment": 5 },
        "round": 1,
        "nbRounds": 7,
        "nbPlayers": 4,
        "startsAt": "2026-11-01T18:00:00Z",
        "createdBy": "Tester",
    })
}
