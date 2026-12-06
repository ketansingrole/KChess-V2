//! The game under way on the Board API: the account's games, its event and board streams, its
//! moves and seeks, and its challenges.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::account;
use super::bench::line_game_next;
use super::tournaments::ARENA;
use super::{
    CORRESPONDENCE_GAME, GAME, GAME_LINK, Handle, OPPONENT, START_FEN, Session, ndjson_lines,
    refuse, reply, stream,
};

/// Black answers White's moves from this line while the game follows it.
const REPLIES: [(&str, &str); 3] = [("e2e4", "e7e5"), ("g1f3", "b8c6"), ("f1c4", "g8f6")];

/// The account and its games: what it plays, its streams and its moves, seeks and arena joins.
pub(super) fn own_games(
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let stream_path = format!("/api/board/game/stream/{GAME}");
    let path = request.path();
    Some(match (request.method.as_str(), path) {
        ("GET", "/api/account") => {
            let username = session.lock().username.clone();
            reply(out, &account(&username))
        }
        ("GET", "/api/account/playing") => playing(request, session, out),
        ("GET", p) if p == format!("/api/board/game/stream/{CORRESPONDENCE_GAME}") => {
            let moves = session.lock().correspondence_moves.clone();
            ndjson_lines(
                out,
                &[json!({
                    "type": "gameFull",
                    "id": CORRESPONDENCE_GAME,
                    "white": {},
                    "black": {},
                    "speed": "correspondence",
                    "state": { "type": "gameState", "moves": moves, "status": "started" },
                })],
            )
        }
        ("GET", "/api/stream/event") => event_stream(session, out),
        ("GET", p) if p == stream_path => board_stream(session, out),
        // Joining the public arena, with its entry code when one is given.
        ("POST", p) if p == format!("/api/tournament/{ARENA}/join") => {
            let mut session = session.lock();
            session.writes.push(format!("POST {p} {}", request.body));
            reply(out, &json!({ "ok": true }))
        }
        ("POST", p) if p.starts_with("/api/board/game/") => {
            write_game(session, p);
            reply(out, &json!({ "ok": true }))
        }
        // A seek is recorded with what it asks for; nobody takes it up. As on Lichess, it lasts
        // while its request stays open, until the app cancels it by hanging up.
        ("POST", "/api/board/seek") => {
            session
                .lock()
                .writes
                .push(format!("POST /api/board/seek {}", request.body));
            let open = move || !session.lock().revoked;
            stream(out, Vec::new(), open, |_| None)
        }
        _ => return None,
    })
}

/// The games under way, once the playing hold lets them go; the first check of a login may fail.
fn playing(request: &Request, session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    while session.lock().hold_playing {
        std::thread::sleep(Duration::from_millis(5));
    }
    if request.query_string().is_empty() {
        session.lock().checked = true;
        if session.lock().fail_check {
            return kchess_testkit::json(out, 503, &json!({ "error": "Unavailable" }));
        }
    }
    let session = session.lock();
    let mut playing: Vec<Value> = session
        .game
        .then(|| summary(session.elsewhere, session.variant))
        .filter(|_| session.finished.is_none())
        .into_iter()
        .collect();
    if session.correspondence_turn {
        let mut game = summary(false, None);
        game["gameId"] = json!(CORRESPONDENCE_GAME);
        game["fullId"] = json!(format!("{CORRESPONDENCE_GAME}abcd"));
        game["speed"] = json!("correspondence");
        game["perf"] = json!("correspondence");
        game["secondsLeft"] = json!(259_200);
        playing.push(game);
    }
    reply(out, &json!({ "nowPlaying": playing }))
}

/// The account's event stream: the game under way and the inbox, then what a test queues.
fn event_stream(session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    let (start, elsewhere, variant) = {
        let mut session = session.lock();
        session.streams += 1;
        session.listening += 1;
        // Only a game still under way is announced, as on Lichess (and as
        // `/api/account/playing` answers). A finished one announced again when a new seek
        // reopened this stream read as the seek's game: the core took it up and cancelled
        // the seek, before it was sent when the run was slow (New opponent, Linux CI).
        (
            session.game && session.finished.is_none(),
            session.elsewhere,
            session.variant,
        )
    };
    let first: Vec<Value> = start
        .then(|| json!({ "type": "gameStart", "game": summary(elsewhere, variant) }))
        .into_iter()
        .chain(session.lock().inbox.iter().cloned())
        .collect();
    let listening = session.clone();
    // A refused game's announcement comes after the refusal, the order that once lost it.
    let waited = Instant::now();
    while session.lock().board_refused
        && session.lock().refusals == 0
        && waited.elapsed() < Duration::from_secs(5)
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    let open = {
        let session = session.clone();
        move || !session.lock().revoked
    };
    let queued = session.clone();
    // Until the app hangs up (a keep-alive fails to send) or the login is revoked; the
    // events a test queues go out as they come.
    let ended = stream(out, first, open, move |_| {
        let mut session = queued.lock();
        let event = (!session.events.is_empty()).then(|| session.events.remove(0))?;
        if event["type"] == "challenge" {
            session.inbox.push(event.clone());
        }
        Some(event)
    });
    listening.lock().listening -= 1;
    ended
}

/// The game's board stream: refused, played out by itself, or each new state as it comes.
fn board_stream(session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    let (first, seen, heard, elsewhere) = {
        let mut session = session.lock();
        session.board_streams += 1;
        let refused = session.elsewhere || session.board_refused;
        (full(&session), session.version, session.chat.len(), refused)
    };
    if elsewhere {
        session.lock().refusals += 1;
        return refuse(
            out,
            &json!({ "error": "This game cannot be played with the Board API." }),
        );
    }
    let autoplay = session.lock().autoplay;
    if let Some(line) = autoplay {
        let since = Instant::now();
        let watched = session.clone();
        return stream(
            out,
            vec![first],
            move || !watched.lock().board_refused,
            move |sent| line_game_next(line, sent, since),
        );
    }
    // The lines said before the stream opened are not sent again: as on Lichess, the chat's read
    // brings them.
    let (mut seen, mut heard) = (seen, heard);
    let watched = session.clone();
    stream(
        out,
        vec![first],
        // Refusing the game later ends its open stream; the app's reconnect gets the 400.
        move || !watched.lock().board_refused,
        move |_| {
            let session = session.lock();
            if let Some((user, text)) = session.chat.get(heard) {
                heard += 1;
                return Some(json!({
                    "type": "chatLine", "room": "player", "username": user, "text": text,
                }));
            }
            (session.version != seen).then(|| {
                seen = session.version;
                state(&session)
            })
        },
    )
}

/// The account's challenges and the round's writes.
pub(super) fn own_challenges(
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    Some(match (request.method.as_str(), path) {
        ("GET", "/api/challenge") => {
            let inbox: Vec<Value> = session
                .lock()
                .inbox
                .iter()
                .map(|event| event["challenge"].clone())
                .collect();
            reply(out, &json!({ "in": inbox, "out": [] }))
        }
        // A game against the computer starts at once, as the event stream then says.
        ("POST", "/api/challenge/ai") => {
            let mut session = session.lock();
            session
                .writes
                .push(format!("POST /api/challenge/ai {}", request.body));
            session.game = true;
            let level = request
                .body
                .split('&')
                .find_map(|pair| pair.strip_prefix("level="))
                .and_then(|level| level.parse().ok());
            session.ai = level;
            let mut game = summary(false, None);
            game["opponent"] = json!({
                "id": null,
                "username": format!("A.I. level {}", level.unwrap_or(1)),
                "ai": level,
            });
            session
                .events
                .push(json!({ "type": "gameStart", "game": game }));
            session.changed();
            kchess_testkit::json(
                out,
                201,
                &json!({ "id": GAME, "speed": "rapid", "rated": false, "player": "white",
                         "fullId": format!("{GAME}abcd") }),
            )
        }
        // A game link, which nobody opens.
        ("POST", "/api/challenge/open") => {
            session
                .lock()
                .writes
                .push(format!("POST /api/challenge/open {}", request.body));
            let url = format!("https://lichess.org/{GAME_LINK}");
            reply(
                out,
                &json!({
                    "id": GAME_LINK, "url": url, "status": "created",
                    "challenger": null, "destUser": null,
                    "urlWhite": format!("{url}?color=white"), "urlBlack": format!("{url}?color=black"),
                }),
            )
        }
        // A challenge by its link: Bob's to the account, still open.
        ("GET", p) if p.starts_with("/api/challenge/") && p.ends_with("/show") => {
            let id = p
                .trim_start_matches("/api/challenge/")
                .trim_end_matches("/show")
                .to_string();
            let username = session.lock().username.clone();
            reply(
                out,
                &json!({
                    "id": id,
                    "url": format!("https://lichess.org/{id}"),
                    "status": "created",
                    "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
                    "destUser": { "id": username.to_lowercase(), "name": username, "rating": 1500 },
                    "variant": { "key": "standard", "name": "Standard" },
                    "rated": false,
                    "speed": "rapid",
                    "timeControl": { "type": "clock", "limit": 600, "increment": 5 },
                    "color": "white",
                    "perf": { "icon": "", "name": "Rapid" },
                    "direction": "in",
                }),
            )
        }
        // Time given to the opponent of the game under way.
        ("POST", p) if p.starts_with("/api/round/") => {
            session.lock().writes.push(format!("POST {p}"));
            reply(out, &json!({ "ok": true }))
        }
        ("POST", p) if p.starts_with("/api/challenge/") => {
            let mut answered = session.lock();
            answered.writes.push(format!("POST {p}"));
            if let Some(id) = p
                .strip_prefix("/api/challenge/")
                .and_then(|rest| rest.split('/').next())
            {
                answered
                    .inbox
                    .retain(|event| event["challenge"]["id"] != id);
            }
            drop(answered);
            reply(out, &json!({ "ok": true }))
        }
        _ => return None,
    })
}

/// The app acted in the game: Lichess records it, and Black answers a move.
fn write_game(session: &Handle, path: &str) {
    let mut session = session.lock();
    session.writes.push(format!("POST {path}"));
    let action = path.trim_start_matches("/api/board/game/");
    let action = action.split_once('/').map_or("", |(_, action)| action);
    match action.split('/').collect::<Vec<_>>().as_slice() {
        ["move", uci] => {
            session.moves.push((*uci).to_string());
            if let Some((_, reply)) = REPLIES.iter().find(|(played, _)| played == uci) {
                session.moves.push((*reply).to_string());
            }
        }
        ["resign"] => {
            session.finished = Some("resign");
            session.winner = Some("black");
        }
        ["abort"] => session.finished = Some("aborted"),
        ["berserk"] if session.tournament.is_some() => session.berserked = true,
        ["draw", "yes"] if session.draw_offered => {
            session.draw_offered = false;
            session.finished = Some("draw");
        }
        ["draw", "no" | "false"] => session.draw_offered = false,
        ["takeback", "yes"] if session.takeback_offered => {
            session.takeback_offered = false;
            let kept = session.moves.len().saturating_sub(1);
            session.moves.truncate(kept);
        }
        ["takeback", "no" | "false"] => session.takeback_offered = false,
        _ => {}
    }
    session.changed();
}

pub(super) fn summary(elsewhere: bool, variant: Option<&str>) -> Value {
    json!({
        "gameId": GAME,
        "fullId": format!("{GAME}abcd"),
        "color": "white",
        "fen": START_FEN,
        "hasMoved": false,
        "isMyTurn": true,
        "lastMove": "",
        "opponent": { "id": OPPONENT.to_lowercase(), "username": OPPONENT, "rating": 1700 },
        "perf": "rapid",
        "rated": false,
        "secondsLeft": 600,
        "source": "lobby",
        "speed": "rapid",
        "variant": { "key": variant.unwrap_or("standard") },
        "compat": { "bot": false, "board": !elsewhere }
    })
}

fn full(session: &Session) -> Value {
    let mut full = json!({
        "type": "gameFull",
        "id": GAME,
        "rated": false,
        "variant": { "key": session.variant.unwrap_or("standard") },
        "clock": { "initial": 600_000, "increment": 5_000 },
        "speed": "rapid",
        "perf": { "name": "Rapid" },
        "createdAt": 1_600_000_000_000u64,
        "white": { "id": session.username.to_lowercase(), "name": session.username, "rating": 1720 },
        "black": { "id": OPPONENT.to_lowercase(), "name": OPPONENT, "rating": 1700 },
        "initialFen": "startpos",
        "state": state(session)
    });
    if let Some(tournament) = session.tournament {
        full["tournamentId"] = json!(tournament);
    }
    if let Some(level) = session.ai {
        full["black"] = json!({ "aiLevel": level });
    }
    if session.correspondence {
        full["clock"] = Value::Null;
        full["daysPerTurn"] = json!(3);
        full["speed"] = json!("correspondence");
        full["perf"] = json!({ "name": "Correspondence" });
    }
    full
}

fn state(session: &Session) -> Value {
    let mut state = json!({
        "type": "gameState",
        "moves": session.moves.join(" "),
        "wtime": if session.berserked { 300_000 } else { 600_000 },
        "btime": 600_000,
        "winc": 5_000,
        "binc": 5_000,
        "status": session.finished.unwrap_or("started"),
        "bdraw": session.draw_offered,
        "btakeback": session.takeback_offered,
    });
    if let Some(winner) = session.winner {
        state["winner"] = json!(winner);
    }
    state
}
