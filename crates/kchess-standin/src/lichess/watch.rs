use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::account;
use super::bench::{BENCH_USERNAME, tv_line};
use super::{ndjson_lines, reply, stream};

pub const TV_RAPID: &str = "kcTvRap1";
pub const TV_ATOMIC: &str = "kcTvAto1";
pub const TV_BLITZ: &str = "kcTvBlz1";
pub const TV_BULLET: &str = "kcTvBul1";
pub const TV_CLASSICAL: &str = "kcTvCls1";
pub const TV_FEATURED: &str = "kcTvFea1";

pub const WATCHED_PLAYER: &str = "Petra";
pub const WATCHED_GAME: &str = "kcPetra1";
pub const IDLE_PLAYER: &str = "Ivo";
pub const STREAMER: &str = "Stella";
pub const STREAMED_GAME: &str = "kcStell1";
pub const THINKING_GAME: &str = "kcThink1";
pub const SIMUL_HOST: &str = "Simone";
pub const SIMUL_GAME: &str = "kcSimul1";
pub const FOLLOWED_PAIR: [&str; 2] = ["Fern", "Gus"];
pub const FOLLOWED_GAME: &str = "kcFollo1";
pub const MORE_GAMES: [&str; 2] = ["kcMore01", "kcMore02"];

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const AFTER_E4_C5: &str = "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
const AFTER_E4_D5_EXD5_QXD5_NC3: &str =
    "rnb1kbnr/ppp1pppp/8/3q4/8/2N5/PPPP1PPP/R1BQKBNR b KQkq - 1 3";
const AFTER_E4_E5_NF3_NC6_BC4_BC5: &str =
    "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";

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

pub(super) fn watching(
    stand: &super::Stand,
    out: &mut TcpStream,
    request: &Request,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let method = request.method.as_str();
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
        return Some(reply(out, &json!({ "id": id, "status": status })));
    }
    if method == "GET" && path.eq_ignore_ascii_case(&format!("/api/user/{WATCHED_PLAYER}")) {
        return Some(reply(out, &account(WATCHED_PLAYER)));
    }
    if method == "GET" && path.eq_ignore_ascii_case(&format!("/api/user/{BENCH_USERNAME}")) {
        return Some(reply(out, &account(BENCH_USERNAME)));
    }
    if method == "GET"
        && path == format!("/api/game/{TV_FEATURED}/chat")
        && kchess_host::lock(&stand.tv_line).is_some()
    {
        return Some(reply(out, &json!({ "lines": [] })));
    }
    if let Some(id) = path.strip_prefix("/api/stream/game/") {
        let (white, black) = watched_players(id)?;
        let description = json!({
            "id": id, "variant": { "key": "standard" }, "speed": "rapid",
            "status": { "name": "started" },
            "fen": AFTER_E4_C5,
            "lastMove": "c7c5",
            "players": {
                "white": { "user": { "name": white }, "rating": 1900 },
                "black": { "user": { "name": black }, "rating": 1850 },
            },
        });
        return Some(stream(out, vec![description], || true, |_| None));
    }
    if path == format!("/api/game/{WATCHED_GAME}/chat")
        || path == format!("/api/game/{THINKING_GAME}/chat")
    {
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

fn watched_lists(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    let path = request.path();
    let method = request.method.as_str();
    if (method, path) == ("GET", "/api/streamer/live") {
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
    if (method, path) == ("GET", "/api/tv/rapid") {
        let games: Vec<Value> = MORE_GAMES
            .iter()
            .filter_map(|id| watched_players(id).map(|(w, b)| watched_game(id, w, b)))
            .collect();
        return Some(ndjson_lines(out, &games));
    }
    if (method, path) == ("POST", "/api/stream/games-by-users") {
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
    if method == "POST" && path.starts_with("/api/stream/games/") {
        if path.ends_with("/add") {
            return Some(reply(out, &json!({ "ok": true })));
        }
        return Some(stream(out, Vec::new(), || true, |_| None));
    }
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

pub(super) fn tv(
    stand: &super::Stand,
    out: &mut TcpStream,
    request: &Request,
) -> Option<std::io::Result<()>> {
    let games = [
        ("rapid", TV_RAPID, "standard", AFTER_E4_C5, "e4 c5"),
        ("atomic", TV_ATOMIC, "atomic", START, ""),
        ("featured", TV_FEATURED, "standard", AFTER_E4_C5, "e4 c5"),
        (
            "blitz",
            TV_BLITZ,
            "standard",
            AFTER_E4_D5_EXD5_QXD5_NC3,
            "e4 d5",
        ),
        (
            "bullet",
            TV_BULLET,
            "standard",
            AFTER_E4_E5_NF3_NC6_BC4_BC5,
            "e4 e5 Nf3",
        ),
        ("classical", TV_CLASSICAL, "standard", AFTER_E4_C5, ""),
    ];
    let players = json!([
        { "color": "white", "user": { "name": "A" }, "rating": 2000, "seconds": 600 },
        { "color": "black", "user": { "name": "B" }, "rating": 2000, "seconds": 600 },
    ]);
    let path = request.path();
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
        if let Some(line) = *kchess_host::lock(&stand.tv_line) {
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
        if *id == TV_CLASSICAL {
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
