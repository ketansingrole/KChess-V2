//! Watch: Lichess TV, a player's game and its chat, streamers, simuls, the followed players' games
//! and boards side by side.

use std::net::TcpStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::account;
use super::bench::{BENCH_USERNAME, TV_LINE, tv_line};
use super::{ndjson_lines, reply, stream};

/// The games Lichess TV features on its Rapid and Atomic channels.
pub const TV_RAPID: &str = "kcTvRap1";
pub const TV_ATOMIC: &str = "kcTvAto1";
/// TV's Blitz, Bullet and Classical games, whose exports leave out the last three plies as
/// Lichess's do: Blitz's three are the only ones that lead to its position, Bullet's could have
/// come in either order, and Classical's export fails until `TV_CLASSICAL_EXPORTED` is set.
pub const TV_BLITZ: &str = "kcTvBlz1";
pub const TV_BULLET: &str = "kcTvBul1";
pub const TV_CLASSICAL: &str = "kcTvCls1";
pub static TV_CLASSICAL_EXPORTED: AtomicBool = AtomicBool::new(false);
/// The game Lichess TV features above its channels.
pub const TV_FEATURED: &str = "kcTvFea1";

/// A player who is playing `WATCHED_GAME`, whose spectators chat in it; one who played and is
/// not playing now; and a streamer, playing `STREAMED_GAME`.
pub const WATCHED_PLAYER: &str = "Petra";
pub const WATCHED_GAME: &str = "kcPetra1";
pub const IDLE_PLAYER: &str = "Ivo";
pub const STREAMER: &str = "Stella";
pub const STREAMED_GAME: &str = "kcStell1";
/// A game whose players think and think: its stream says nothing after its description, while
/// its spectators chat.
pub const THINKING_GAME: &str = "kcThink1";
/// The host of the simul running now, playing `SIMUL_GAME` in it; another simul still takes
/// players.
pub const SIMUL_HOST: &str = "Simone";
pub const SIMUL_GAME: &str = "kcSimul1";
/// Two followed players playing each other: the only pair the followed players' games stream
/// lists a game for.
pub const FOLLOWED_PAIR: [&str; 2] = ["Fern", "Gus"];
pub const FOLLOWED_GAME: &str = "kcFollo1";
/// Rapid's other games in progress, beside its featured one.
pub const MORE_GAMES: [&str; 2] = ["kcMore01", "kcMore02"];

/// Watch's public requests, as "POST /api/stream/games/kchess-…/add kcMore02" (method, path,
/// then the body if any): tests run side by side, so each reads the lines naming its own ids.
static WATCH_SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(super) fn sent(request: &Request) {
    let line = format!(
        "{} {} {}",
        request.method,
        request.path(),
        request.body.trim()
    );
    kchess_host::lock(&WATCH_SENT).push(line.trim_end().to_string());
}

/// The lines of `WATCH_SENT` that contain `text`.
pub fn watch_sent(text: &str) -> Vec<String> {
    kchess_host::lock(&WATCH_SENT)
        .iter()
        .filter(|line| line.contains(text))
        .cloned()
        .collect()
}

/// A game of Watch's fixtures as Lichess's export writes it, two moves in.
fn watched_game(id: &str, white: &str, black: &str) -> Value {
    json!({
        "id": id, "variant": "standard", "speed": "rapid", "rated": true,
        "status": "started", "moves": "e4 c5",
        "players": {
            "white": { "user": { "name": white }, "rating": 1900 },
            "black": { "user": { "name": black }, "rating": 1850 },
        },
    })
}

/// The players of each of Watch's games.
fn watched_players(id: &str) -> Option<(&'static str, &'static str)> {
    match id {
        WATCHED_GAME => Some((WATCHED_PLAYER, "Rook")),
        THINKING_GAME => Some(("Theo", "Rook")),
        STREAMED_GAME => Some((STREAMER, "Bishop")),
        SIMUL_GAME => Some((SIMUL_HOST, "Knight")),
        FOLLOWED_GAME => Some((FOLLOWED_PAIR[0], FOLLOWED_PAIR[1])),
        id if id == MORE_GAMES[0] => Some(("Ada", "Bo")),
        id if id == MORE_GAMES[1] => Some(("Cy", "Di")),
        _ => None,
    }
}

/// Watch's public reads; `None` for any other request.
pub(super) fn watching(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    let path = request.path();
    let method = request.method.as_str();
    // A player's game: the one they are playing, or the last they played.
    if let Some(name) = path
        .strip_prefix("/api/user/")
        .and_then(|rest| rest.strip_suffix("/current-game"))
    {
        let (id, status) = if name.eq_ignore_ascii_case(WATCHED_PLAYER) {
            (WATCHED_GAME, "started")
        } else if name.eq_ignore_ascii_case(STREAMER) {
            (STREAMED_GAME, "started")
        } else if name.eq_ignore_ascii_case(IDLE_PLAYER) {
            ("kcIvoOld", "mate")
        } else {
            return None;
        };
        sent(request);
        return Some(reply(out, &json!({ "id": id, "status": status })));
    }
    // The watched player's profile, which Players opens.
    if method == "GET" && path.eq_ignore_ascii_case(&format!("/api/user/{WATCHED_PLAYER}")) {
        return Some(reply(out, &account(WATCHED_PLAYER)));
    }
    // The benchmark's account, whose profile the Online page reads without signing in.
    if method == "GET" && path.eq_ignore_ascii_case(&format!("/api/user/{BENCH_USERNAME}")) {
        return Some(reply(out, &account(BENCH_USERNAME)));
    }
    // While the benchmark's TV plays, its game's spectators say nothing.
    if method == "GET"
        && path == format!("/api/game/{TV_FEATURED}/chat")
        && kchess_host::lock(&TV_LINE).is_some()
    {
        return Some(reply(out, &json!({ "lines": [] })));
    }
    // A game's spectator stream: its description, then nothing until the app hangs up. Every
    // one is noted, so a test sees a game opened that should not have been.
    if let Some(id) = path.strip_prefix("/api/stream/game/") {
        sent(request);
        let (white, black) = watched_players(id)?;
        let description = json!({
            "id": id, "variant": { "key": "standard" }, "speed": "rapid",
            "status": { "name": "started" },
            "fen": "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            "lastMove": "c7c5",
            "players": {
                "white": { "user": { "name": white }, "rating": 1900 },
                "black": { "user": { "name": black }, "rating": 1850 },
            },
        });
        return Some(stream(out, vec![description], || true, |_| None));
    }
    // The watched player's game has a spectator chat, and so has the thinking one.
    if path == format!("/api/game/{WATCHED_GAME}/chat")
        || path == format!("/api/game/{THINKING_GAME}/chat")
    {
        sent(request);
        return Some(reply(
            out,
            &json!({ "lines": [
                { "user": "kibitzer", "text": "Nice opening" },
                { "user": "lichess", "text": "Good luck" },
            ] }),
        ));
    }
    watched_lists(out, request)
}

/// Watch's public lists: streamers, simuls, a channel's other games, the followed players' games
/// and boards side by side, and their positions; `None` for any other request.
fn watched_lists(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    let path = request.path();
    let method = request.method.as_str();
    if (method, path) == ("GET", "/api/streamer/live") {
        sent(request);
        return Some(reply(
            out,
            &json!([{
                "name": STREAMER, "id": STREAMER.to_lowercase(), "title": "IM",
                "stream": { "service": "twitch", "status": "Blitz with viewers", "lang": "en" },
                "streamer": { "name": STREAMER, "headline": "Daily blitz" },
            }]),
        ));
    }
    if (method, path) == ("GET", "/api/simul") {
        sent(request);
        let simul = |id: &str, host: &str, running: bool| {
            json!({
                "id": id, "name": host, "fullName": format!("{host} simul"),
                "host": { "name": host, "id": host.to_lowercase(), "rating": 2210,
                          "gameId": running.then_some(SIMUL_GAME) },
                "variants": [{ "key": "standard", "name": "Standard" }],
                "isCreated": !running, "isRunning": running, "isFinished": false,
                "nbApplicants": if running { 0 } else { 4 },
                "nbPairings": if running { 12 } else { 0 },
            })
        };
        return Some(reply(
            out,
            &json!({
                "pending": [],
                "created": [simul("kcSimWt1", "Walter", false)],
                "started": [simul("kcSimRn1", SIMUL_HOST, true)],
                "finished": [],
            }),
        ));
    }
    // Rapid's best games in progress.
    if (method, path) == ("GET", "/api/tv/rapid") {
        sent(request);
        let games: Vec<Value> = MORE_GAMES
            .iter()
            .filter_map(|id| watched_players(id).map(|(w, b)| watched_game(id, w, b)))
            .collect();
        return Some(ndjson_lines(out, &games));
    }
    // The followed players' games: a game only between two of the players named, as Lichess.
    if (method, path) == ("POST", "/api/stream/games-by-users") {
        sent(request);
        let names: Vec<String> = request
            .body
            .split(',')
            .map(|name| name.trim().to_lowercase())
            .collect();
        let both = FOLLOWED_PAIR
            .iter()
            .all(|player| names.contains(&player.to_lowercase()));
        let game = json!({
            "id": FOLLOWED_GAME, "rated": true, "variant": "standard", "speed": "rapid",
            "status": 20, "statusName": "started",
            "players": {
                "white": { "userId": FOLLOWED_PAIR[0].to_lowercase(), "rating": 1900 },
                "black": { "userId": FOLLOWED_PAIR[1].to_lowercase(), "rating": 1850 },
            },
        });
        let first = if both { vec![game] } else { Vec::new() };
        return Some(stream(out, first, || true, |_| None));
    }
    // Boards side by side: games added to an open stream, and the stream itself.
    if method == "POST" && path.starts_with("/api/stream/games/") {
        sent(request);
        if path.ends_with("/add") {
            return Some(reply(out, &json!({ "ok": true })));
        }
        return Some(stream(out, Vec::new(), || true, |_| None));
    }
    // The boards' positions, read from the export.
    if (method, path) == ("POST", "/api/games/export/_ids") {
        let games: Option<Vec<Value>> = request
            .body
            .split(',')
            .map(|id| watched_players(id.trim()).map(|(w, b)| watched_game(id.trim(), w, b)))
            .collect();
        return games.map(|games| ndjson_lines(out, &games));
    }
    None
}

/// TV's feeds and the featured games' exports.
pub(super) fn tv(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let games = [
        (
            "rapid",
            TV_RAPID,
            "standard",
            "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            "e4 c5",
        ),
        ("atomic", TV_ATOMIC, "atomic", start, ""),
        (
            "featured",
            TV_FEATURED,
            "standard",
            "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            "e4 c5",
        ),
        (
            "blitz",
            TV_BLITZ,
            "standard",
            // 1. e4 d5 2. exd5 Qxd5 3. Nc3
            "rnb1kbnr/ppp1pppp/8/3q4/8/2N5/PPPP1PPP/R1BQKBNR b KQkq - 1 3",
            "e4 d5",
        ),
        (
            "bullet",
            TV_BULLET,
            "standard",
            // 1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5
            "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
            "e4 e5 Nf3",
        ),
        (
            "classical",
            TV_CLASSICAL,
            "standard",
            "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            "",
        ),
    ];
    let players = json!([
        { "color": "white", "user": { "name": "A" }, "rating": 2000, "seconds": 600 },
        { "color": "black", "user": { "name": "B" }, "rating": 2000, "seconds": 600 },
    ]);
    let path = request.path();
    // Lichess's featured game has a feed of its own, with no channel in its path.
    let channel = if path == "/api/tv/feed" {
        Some("featured")
    } else {
        path.strip_prefix("/api/tv/")
            .and_then(|rest| rest.strip_suffix("/feed"))
            .filter(|channel| *channel != "featured")
    };
    if request.method == "GET"
        && let Some(channel) = channel
    {
        if channel == "featured" {
            sent(request);
        }
        // The benchmark's TV plays its line on every channel, Top rated (`best`, which the Watch
        // page opens first and the tests leave failing) among them.
        if let Some(line) = *kchess_host::lock(&TV_LINE) {
            let id = games
                .iter()
                .find(|game| game.0 == channel)
                .map_or(TV_FEATURED, |game| game.1);
            return Some(tv_line(out, id, players, line));
        }
        let (_, id, _, fen, _) = games.iter().find(|game| game.0 == channel)?;
        let featured = json!({
            "t": "featured",
            "d": { "id": id, "orientation": "white", "players": players, "fen": fen },
        });
        return Some(stream(out, vec![featured], || true, |_| None));
    }
    if (request.method.as_str(), path) == ("POST", "/api/games/export/_ids") {
        let (_, id, variant, _, moves) = games.iter().find(|game| request.body.trim() == game.1)?;
        if *id == TV_CLASSICAL && !TV_CLASSICAL_EXPORTED.load(Ordering::SeqCst) {
            return Some(kchess_testkit::json(
                out,
                500,
                &json!({ "error": "Internal server error" }),
            ));
        }
        let game = json!({
            "id": id, "variant": variant, "speed": "rapid", "rated": true,
            "status": "started", "moves": moves,
            "clock": { "initial": 600, "increment": 0 },
            "players": {
                "white": { "user": { "name": "A" }, "rating": 2000 },
                "black": { "user": { "name": "B" }, "rating": 2000 },
            },
        });
        return Some(ndjson_lines(out, &[game]));
    }
    None
}

/// A player only the one test of Watch's followed players follows, online once its switch is set.
pub const COMES_ONLINE_ON_WATCH: &str = "Wanda";
pub static COMES_ONLINE_ON_WATCH_NOW: AtomicBool = AtomicBool::new(false);
