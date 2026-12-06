//! The stand-in teams: finding them, their members and events, messages, join requests and writes.

use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::tournaments::done_arena_listed;
use super::{Handle, ndjson, ndjson_lines, reply};

/// The stand-in teams: `TEAM`, which reviews who joins and which the account leads when
/// `Session::teams` is set; `OPEN_TEAM`, which anyone may join; and `QUIET_TEAM`, which reviews
/// who joins.
pub const TEAM: &str = "kc-club";
pub const OPEN_TEAM: &str = "kc-open";
pub const QUIET_TEAM: &str = "kc-quiet";
/// Who asks to join `TEAM`, and the member the account removes.
pub const HOPEFUL: &str = "Hopeful";
pub const MEMBERS: usize = 25;

/// A stand-in team as Lichess sends it, as `session`'s account sees it.
fn team(id: &str, session: Option<&Handle>) -> Value {
    let (name, open, leader, members) = match id {
        TEAM => ("KChess Club", false, "Tester", MEMBERS),
        OPEN_TEAM => ("Open Knights", true, "Knight", 2),
        _ => ("Quiet Bishops", false, "Bishop", 2),
    };
    let mut team = json!({
        "id": id,
        "name": name,
        "description": format!("{name} plays every Thursday."),
        "open": open,
        "leader": { "id": leader.to_lowercase(), "name": leader },
        "leaders": [{ "id": leader.to_lowercase(), "name": leader }],
        "nbMembers": members,
    });
    if let Some(session) = session {
        let session = session.lock();
        let joined = if id == TEAM {
            session.teams
        } else {
            session.joined_teams.iter().any(|joined| joined == id)
        };
        team["joined"] = json!(joined);
        team["requested"] = json!(session.requested_teams.iter().any(|asked| asked == id));
    }
    team
}

/// The public team routes `serve` answers, or None for another path.
pub(super) fn team_public(
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let known = |id: &str| [TEAM, OPEN_TEAM, QUIET_TEAM].contains(&id);
    let paged = |teams: Vec<Value>, page: u32, pages: u32, total: u32| {
        json!({ "currentPage": page, "maxPerPage": 15, "currentPageResults": teams,
                "previousPage": null, "nextPage": null, "nbResults": total, "nbPages": pages })
    };
    if request.method != "GET" {
        return None;
    }
    // The most popular teams, two pages; a search finds `QUIET_TEAM` by "quiet" and nothing else.
    if path == "/api/team/all" {
        let answer = if request.query("page").as_deref() == Some("2") {
            paged(vec![team(QUIET_TEAM, None)], 2, 2, 3)
        } else {
            paged(vec![team(TEAM, None), team(OPEN_TEAM, None)], 1, 2, 3)
        };
        return Some(reply(out, &answer));
    }
    if path == "/api/team/search" {
        let text = request.query("text").unwrap_or_default().to_lowercase();
        let found = if text.contains("quiet") {
            vec![team(QUIET_TEAM, None)]
        } else {
            Vec::new()
        };
        let count = found.len() as u32;
        return Some(reply(out, &paged(found, 1, 1, count)));
    }
    let rest = path.strip_prefix("/api/team/")?;
    let (id, part) = rest.split_once('/').unwrap_or((rest, ""));
    if !known(id) {
        return None;
    }
    Some(match part {
        "" => reply(out, &team(id, session)),
        // `TEAM`'s members, the latest first: `MEMBERS - 1` of them, then the account.
        "users" => {
            let mut members: Vec<Value> = (1..MEMBERS)
                .map(|n| {
                    json!({ "id": format!("member{n:02}"), "name": format!("Member{n:02}"),
                                 "joinedTeamAt": 1_793_000_000_000i64 - n as i64 * 60_000 })
                })
                .collect();
            members.push(json!({ "id": "tester", "name": "Tester", "title": "NM" }));
            if id != TEAM {
                members.truncate(2);
            }
            ndjson_lines(out, &members)
        }
        "arena" if id == TEAM => ndjson_lines(out, &[done_arena_listed()]),
        "arena" | "swiss" => ndjson(out),
        _ => return None,
    })
}

/// The signed-in team routes: the messages of the account's teams, `TEAM`'s join requests, and
/// the writes, recorded with what they send and answered as Lichess does; None for another
/// request.
pub(super) fn team_signed(
    session: &Handle,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let message = json!({ "msg": { "id": "TeamMsg1", "team": { "id": TEAM, "name": "KChess Club" },
        "text": "Club Swiss on Thursday at 8.", "sender": { "id": "tester", "name": "Tester" },
        "date": 1_793_000_000_000i64 }, "seen": false });
    let updates = |results: Vec<Value>| {
        json!({ "updates": { "currentPage": 1, "maxPerPage": 6, "currentPageResults": results,
                "previousPage": null, "nextPage": null, "nbResults": results.len(),
                "nbPages": 1 }, "byTeam": [] })
    };
    if request.method == "GET" {
        return Some(match path {
            // The account's teams: `TEAM` when it is in the stand-in teams.
            p if p.starts_with("/api/team/of/") => {
                let teams = if session.lock().teams {
                    vec![team(TEAM, Some(session))]
                } else {
                    Vec::new()
                };
                reply(out, &json!(teams))
            }
            "/team/updates" => {
                let mine = if session.lock().teams {
                    vec![message]
                } else {
                    Vec::new()
                };
                reply(out, &updates(mine))
            }
            p if p == format!("/team/updates/{TEAM}") => reply(out, &updates(vec![message])),
            p if p == format!("/api/team/{TEAM}/requests") => reply(
                out,
                &json!([{
                    "request": { "userId": HOPEFUL.to_lowercase(), "teamId": TEAM,
                                 "date": 1_793_000_000_000i64,
                                 "message": "I play every Thursday and would love to join." },
                    "user": { "id": HOPEFUL.to_lowercase(), "username": HOPEFUL },
                }]),
            ),
            _ => return None,
        });
    }
    let team_write = path.starts_with("/team/") || path.starts_with(&format!("/api/team/{TEAM}/"));
    if request.method != "POST" || !team_write {
        return None;
    }
    let mut session = session.lock();
    session.writes.push(format!("POST {path} {}", request.body));
    let id = path
        .trim_start_matches("/team/")
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    if path.ends_with("/join") {
        if id == OPEN_TEAM {
            session.joined_teams.push(id);
        } else {
            session.requested_teams.push(id);
        }
    } else if path.ends_with("/quit") {
        session.joined_teams.retain(|joined| *joined != id);
        if id == TEAM {
            session.teams = false;
        }
    }
    Some(reply(out, &json!({ "ok": true })))
}
