//! The account itself: its profile and settings, its chats and synced games, and the public reads
//! about accounts (permissions, profiles, activity).

use std::net::TcpStream;
use std::time::Duration;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::{GAME, Handle, every_scope, ndjson_lines, reply, server};

/// The public reads about accounts: which permissions logins have, the server's version, a
/// player's activity and profiles.
pub(super) fn public_accounts(
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    // Lichess says which permissions each login has, by the logins in the body: every one KChess
    // asks for, or the first few for a login granted before the rest were added.
    if (request.method.as_str(), request.path()) == ("POST", "/api/token/test") {
        let sessions = kchess_host::lock(&server().sessions);
        let answer: serde_json::Map<String, Value> = request
            .body
            .split(',')
            .map(|token| {
                let known = token
                    .strip_prefix("lip_e2e_")
                    .and_then(|code| sessions.get(code))
                    .map(|session| {
                        let scopes = if session.lock().old_login {
                            "board:play,challenge:read,challenge:write".to_string()
                        } else {
                            every_scope()
                        };
                        json!({ "scopes": scopes, "expires": null })
                    })
                    .unwrap_or(Value::Null);
                (token.to_string(), known)
            })
            .collect();
        drop(sessions);
        return Some(reply(out, &Value::Object(answer)));
    }
    if (request.method.as_str(), request.path()) == ("GET", "/api/version") {
        return Some(reply(
            out,
            &json!({ "server": { "date": "2026-11-30T16:36:04Z", "commit": "090c812efcf2" } }),
        ));
    }
    // A player's activity is public too: a few weeks of it, which each name staggers.
    if let Some(name) = request
        .path()
        .strip_prefix("/api/user/")
        .and_then(|rest| rest.strip_suffix("/activity"))
    {
        return Some(reply(out, &activity(name)));
    }
    // Profiles are public: many at once, by the comma-separated names in the body.
    if request.method == "POST" && request.path() == "/api/users" {
        let played = kchess_host::lock(&server().played);
        let users: Vec<Value> = request
            .body
            .split(',')
            .map(|name| {
                let mut user = account(name.trim());
                user["playTime"]["total"] = json!(
                    360_000
                        + played
                            .get(&name.trim().to_lowercase())
                            .copied()
                            .unwrap_or(0)
                );
                user
            })
            .collect();
        return Some(reply(out, &json!(users)));
    }
    None
}

/// The account's chats, crosstables, synced games and settings.
pub(super) fn own_account(
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    Some(match (request.method.as_str(), path) {
        ("GET", p) if p == format!("/api/board/game/{GAME}/chat") => {
            let lines: Vec<Value> = session
                .lock()
                .chat
                .iter()
                .map(|(user, text)| json!({ "user": user, "text": text }))
                .collect();
            reply(out, &json!(lines))
        }
        ("GET", p) if p.ends_with("/chat") => reply(out, &json!([])),
        ("GET", p) if p.starts_with("/api/crosstable/") => {
            reply(out, &json!({ "users": {}, "nbGames": 0 }))
        }
        ("GET", p) if p.starts_with("/api/games/user/") => {
            hold_games(session);
            let synced = session.lock().synced.clone();
            ndjson_lines(out, &synced)
        }
        ("GET", "/api/account/email") => reply(out, &json!({ "email": ACCOUNT_EMAIL })),
        ("GET", "/api/account/kid") => {
            let kid = session.lock().kid;
            reply(out, &json!({ "kid": kid }))
        }
        ("POST", "/api/account/kid") => {
            let mut session = session.lock();
            session.kid = request.query("v").as_deref() == Some("true");
            session
                .writes
                .push(format!("POST /api/account/kid?{}", request.query_string()));
            reply(out, &json!({ "ok": true }))
        }
        // Merida pieces on the blue board, always a queen, coordinates outside; the rest as a new
        // KChess profile has it.
        ("GET", "/api/account/preferences") => reply(
            out,
            &json!({ "prefs": {
                "pieceSet": "merida", "theme": "blue", "autoQueen": 3, "coords": 2,
                "premove": true, "destination": true, "highlight": true
            }, "language": "en-GB" }),
        ),

        _ => return None,
    })
}

/// The connected account's email address.
pub const ACCOUNT_EMAIL: &str = "tester@example.org";

/// The account's game download waits while `hold_games` is set: a sync still running.
pub(super) fn hold_games(session: &Handle) {
    while session.lock().hold_games {
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn account(username: &str) -> Value {
    json!({
        "id": username.to_lowercase(),
        "username": username,
        "createdAt": 1_600_000_000_000u64,
        "seenAt": 1_600_000_000_000u64,
        "perfs": { "rapid": { "games": 80, "rating": 1720, "rd": 60, "prog": 4 } },
        "count": { "all": 80, "rated": 80, "win": 40, "loss": 30, "draw": 10 },
        "playTime": { "total": 360_000, "tv": 0 }
    })
}

/// A player's recent activity as Lichess sends it, days ago from today, different for each name
/// so a merged timeline interleaves and its ratings go both ways.
fn activity(name: &str) -> Value {
    const DAY: u64 = 86_400_000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let today = now - now % DAY;
    let seed = name.bytes().map(u64::from).sum::<u64>();
    let shift = seed % 3;
    let base = 1800 + (seed % 7) * 110;
    let day = |ago: u64, body: Value| {
        let start = today - (ago + shift) * DAY;
        let mut day = json!({ "interval": { "start": start, "end": start + DAY } });
        if let (Some(day), Some(body)) = (day.as_object_mut(), body.as_object()) {
            day.extend(body.clone());
        }
        day
    };
    let (win, loss) = (1 + seed % 6, seed % 4);
    let moved = (win as i64 - loss as i64) * 6;
    json!([
        day(
            0,
            json!({
                "games": { "blitz": { "win": win, "loss": loss, "draw": seed % 2,
                                      "rp": { "before": base, "after": base as i64 + moved } } },
                "puzzles": { "score": { "win": 4 + seed % 9, "loss": 1 + seed % 5, "draw": 0,
                                        "rp": { "before": base + 300, "after": base as i64 + 300 - 7 } } },
            })
        ),
        day(
            1,
            json!({
                "tournaments": { "nb": 1, "best": [{ "tournament": { "id": "t", "name": "Hourly Blitz Arena" },
                                                     "nbGames": 6 + seed % 5, "rank": 2 + seed % 30,
                                                     "rankPercent": 1 + seed % 20 }] },
            })
        ),
        day(
            2 + seed % 2,
            json!({
                "follows": { "out": { "ids": ["Fiona"] } },
                "games": { "rapid": { "win": 1, "loss": 0, "draw": 0,
                                      "rp": { "before": base - 90, "after": base - 82 } } },
            })
        ),
        day(
            9,
            json!({
                "studies": [{ "name": "Caro-Kann ideas" }],
                "storm": { "runs": 3, "score": 20 + seed % 30 },
            })
        ),
        day(
            40,
            json!({
                "games": { "bullet": { "win": 0, "loss": 3, "draw": 0,
                                       "rp": { "before": base + 40, "after": base + 4 } } },
            })
        ),
    ])
}
