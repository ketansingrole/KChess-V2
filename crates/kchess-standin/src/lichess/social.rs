//! Linked games and puzzles, anonymous training, puzzle races and the puzzle dashboard, and the
//! account's bookmarks and notes about players.

use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::account;
use super::showcase::showcase_games;
use super::{Handle, ndjson_lines, now_ms, pgn, reply};

/// The public games and puzzles a link or anonymous training fetches.
pub(super) fn public_games(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    // The same game behind a slow link: its answer waits until a test lets it go.
    if (request.method.as_str(), request.path()) == ("POST", "/api/games/export/_ids")
        && request.body.trim() == HELD_GAME
    {
        HELD_GAME_ASKED.store(true, Ordering::SeqCst);
        while !HELD_GAME_RELEASED.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        return Some(pgn(out, LINKED_PGN));
    }
    // The showcase account's games are public too, as the single export sends one (without
    // an account, so named for the showcase test's player).
    if (request.method.as_str(), request.path()) == ("POST", "/api/games/export/_ids")
        && let Some(game) = showcase_games("Showcase")
            .into_iter()
            .find(|game| game["id"].as_str() == Some(request.body.trim()))
    {
        return Some(pgn(out, game["pgn"].as_str().unwrap_or_default()));
    }
    // Games are public: the one a pasted link can fetch here.
    if (request.method.as_str(), request.path()) == ("POST", "/api/games/export/_ids")
        && request.body.trim() == LINKED_GAME
    {
        return Some(pgn(out, LINKED_PGN));
    }
    // Puzzles are public too: the one a pasted training link names.
    if (request.method.as_str(), request.path())
        == ("GET", format!("/api/puzzle/{LINKED_PUZZLE}").as_str())
    {
        return Some(reply(
            out,
            &json!({
                "game": { "id": LINKED_GAME },
                "puzzle": {
                    "id": LINKED_PUZZLE,
                    "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                    "lastMove": "g8f6",
                    "solution": ["h5f7"],
                    "rating": 1100,
                    "themes": ["mateIn1", "short"],
                },
            }),
        ));
    }
    // Anonymous training draws a puzzle, numbered on each draw; only for one theme, so the pages
    // other tests open still find Lichess out of reach.
    if (request.method.as_str(), request.path()) == ("GET", "/api/puzzle/next")
        && request
            .query_string()
            .contains(&format!("angle={TRAINED_THEME}"))
    {
        static DRAWN: AtomicUsize = AtomicUsize::new(0);
        let drawn = DRAWN.fetch_add(1, Ordering::Relaxed);
        return Some(reply(
            out,
            &json!({
                "game": { "id": LINKED_GAME },
                "puzzle": {
                    "id": format!("KcTr{drawn}"),
                    "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                    "lastMove": "g8f6",
                    "solution": ["h5f7"],
                    "rating": 1100,
                    "themes": [TRAINED_THEME],
                },
            }),
        ));
    }
    None
}

/// A finished puzzle race: three racers, one of them anonymous.
pub const RACE: &str = "kcRace1";
/// A puzzle race still running: it ends half a minute after it is first read, its racer's
/// score the more puzzles the more often it is read.
pub const RUNNING_RACE: &str = "kcRace2";
static RUNNING_RACE_READS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static RUNNING_RACE_ENDS: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
/// The theme whose failed puzzles are replayed, from the dashboard: the one trained here, so
/// its results are taken.
pub const REPLAYED: &str = TRAINED_THEME;

/// A player whose profile is public, for notes about them.
pub const RIVAL: &str = "Rival";

/// A puzzle race's results, every rating category's top ten and `RIVAL`'s profile, which are
/// public; None for another request.
pub(super) fn social_public(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    if request.method != "GET" {
        return None;
    }
    if request
        .path()
        .eq_ignore_ascii_case(&format!("/api/user/{RIVAL}"))
    {
        return Some(reply(out, &account(RIVAL)));
    }
    if request.path() == format!("/api/racer/{RACE}") {
        return Some(reply(
            out,
            &json!({ "id": RACE, "owner": "racer1", "startsAt": 1_793_000_000_000i64,
                     "finishesAt": 1_793_000_090_000i64, "puzzles": [{}, {}, {}],
                     "players": [
                         { "name": "Racer1", "id": "racer1", "score": 12 },
                         { "name": "Anonymous fox", "score": 30 },
                         { "name": "Tester", "id": "tester", "score": 21 },
                     ] }),
        ));
    }
    if request.path() == format!("/api/racer/{RUNNING_RACE}") {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as i64);
        let ends = *RUNNING_RACE_ENDS.get_or_init(|| now + 30_000);
        let reads = 1 + RUNNING_RACE_READS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        return Some(reply(
            out,
            &json!({ "id": RUNNING_RACE, "owner": "racer1", "startsAt": ends - 90_000,
                     "finishesAt": ends, "puzzles": [{}, {}, {}],
                     "players": [{ "name": "Racer1", "id": "racer1", "score": reads }] }),
        ));
    }
    if request.path() == "/api/player" {
        let user = |name: &str, perf: &str, rating: u32| {
            json!({ "username": name, "id": name.to_lowercase(),
                    "perfs": { perf: { "rating": rating, "progress": 0 } } })
        };
        return Some(reply(
            out,
            &json!({
                "bullet": [user("BulletKing", "bullet", 3200), user("FastHands", "bullet", 3100)],
                "blitz": [user("BlitzQueen", "blitz", 3050)],
            }),
        ));
    }
    None
}

/// The signed-in account's puzzle dashboard, the failed puzzles it replays, its bookmarks and
/// imported games, and its notes about players; None for another request.
pub(super) fn social_signed(
    session: &Handle,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let username = session.lock().username.clone();
    match request.method.as_str() {
        "GET" if path.starts_with("/api/puzzle/dashboard/") => Some(reply(
            out,
            &json!({ "days": 30, "global": { "nb": 12, "firstWins": 7, "performance": 1600 },
                     "themes": { REPLAYED: { "theme": "Mate in 1", "results": {
                         "nb": 6, "firstWins": 2, "replayWins": 1, "performance": 1400 } } } }),
        )),
        "GET" if path == format!("/api/puzzle/replay/30/{REPLAYED}") => Some(reply(
            out,
            &json!({ "replay": { "days": 30, "theme": REPLAYED, "nb": 1,
                                 "remaining": [LINKED_PUZZLE] },
                     "angle": { "key": REPLAYED, "name": "Mate in 1", "desc": "" } }),
        )),
        "GET" if path == "/api/games/export/bookmarks" => {
            let kept = bookmarks(session);
            let games: Vec<Value> = showcase_games(&username)
                .into_iter()
                .filter(|game| kept.iter().any(|id| game["id"].as_str() == Some(id)))
                .collect();
            Some(ndjson_lines(out, &games))
        }
        "POST" if path.starts_with("/bookmark/") => {
            let id = path.trim_start_matches("/bookmark/").to_string();
            let on = request.query("v") == Some("true".into());
            let mut kept = bookmarks(session);
            kept.retain(|kept| *kept != id);
            if on {
                kept.insert(0, id);
            }
            let mut session = session.lock();
            session.bookmarks = Some(kept);
            session
                .writes
                .push(format!("POST {path}?{}", request.query_string()));
            Some(reply(out, &json!({ "ok": true })))
        }
        "GET" if path == "/api/games/export/imports" => Some(pgn(
            out,
            "[Event \"Club Championship\"]\n[Date \"2026.10.02\"]\n[White \"Ann\"]\n\
             [Black \"Bo\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n\n",
        )),
        _ => {
            // A note about a player: written, or the account's notes read.
            path.strip_prefix("/api/user/")
                .and_then(|rest| rest.strip_suffix("/note"))?;
            if request.method == "POST" {
                let text = request
                    .body
                    .strip_prefix("text=")
                    .unwrap_or_default()
                    .replace('+', " ");
                let mut session = session.lock();
                session.writes.push(format!("POST {path} {}", request.body));
                session
                    .notes
                    .insert(0, json!({ "text": text, "date": now_ms() }));
                return Some(reply(out, &json!({ "ok": true })));
            }
            let notes = session.lock().notes.clone();
            Some(reply(out, &json!(notes)))
        }
    }
}

/// The account's bookmarks, by id: the first two of the showcase's games until changed.
fn bookmarks(session: &Handle) -> Vec<String> {
    let username = session.lock().username.clone();
    session.lock().bookmarks.clone().unwrap_or_else(|| {
        showcase_games(&username)
            .iter()
            .take(2)
            .filter_map(|game| game["id"].as_str().map(str::to_string))
            .collect()
    })
}

/// The game a Lichess link in the analysis board's import names, and its PGN.
pub const LINKED_GAME: &str = "kchessE2";
/// A game whose export is held until `HELD_GAME_RELEASED` (one test uses it).
pub const HELD_GAME: &str = "kchessH1";
pub static HELD_GAME_ASKED: AtomicBool = AtomicBool::new(false);
pub static HELD_GAME_RELEASED: AtomicBool = AtomicBool::new(false);

/// The theme anonymous training draws puzzles in (each one Qxf7#).
pub const TRAINED_THEME: &str = "mateIn1";
/// The puzzle a pasted lichess.org/training link opens.
pub const LINKED_PUZZLE: &str = "KcPz1";
const LINKED_PGN: &str = "[Event \"Rated rapid game\"]\n[Site \"https://lichess.org/kchessE2\"]\n\
[White \"alice\"]\n[Black \"Tester\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 1-0\n";
