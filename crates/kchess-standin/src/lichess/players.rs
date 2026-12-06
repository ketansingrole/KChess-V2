//! The public reads about players: their games, the opening explorer, name search, FIDE, who is
//! online and the leaderboards.

use std::net::TcpStream;
use std::sync::atomic::Ordering;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::hold_games;
use super::showcase::{
    Showcase, showcase_account, showcase_games, showcase_history, showcase_public,
};
use super::watch::{COMES_ONLINE_ON_WATCH, COMES_ONLINE_ON_WATCH_NOW, WATCHED_PLAYER};
use super::{Handle, ndjson, ndjson_lines, not_found, reply};

/// The FIDE player the stand-in Lichess knows, as its spec's example has him.
pub const FIDE_PLAYER: u64 = 35009192;

/// The answer to a FIDE request, as Lichess's spec examples have them: a search for a name with
/// "erigaisi" in it lists two players (none for another), `FIDE_PLAYER` has a card and a history,
/// and any other id is not found (none).
fn fide(request: &Request) -> Option<Value> {
    let arjun = json!({
        "id": FIDE_PLAYER, "name": "Erigaisi Arjun", "federation": "IND", "year": 2003,
        "title": "GM", "standard": 2746, "rapid": 2740, "blitz": 2766, "gender": "M",
    });
    let path = request.path().strip_prefix("/api/fide/player")?;
    match path {
        "" => {
            let query = request.query("q").unwrap_or_default().to_lowercase();
            Some(if query.contains("erigaisi") {
                json!([arjun, {
                    "id": 35009060, "name": "Erigaisi Keerthana", "federation": "IND",
                    "year": 2002, "gender": "F", "inactive": 1,
                }])
            } else {
                json!([])
            })
        }
        "/35009192" => Some(arjun),
        "/35009192/ratings" => Some(json!({
            "standard": [2026032745, 2026042751, 2026062761, 2026072757, 2026082759, 2026102746],
            "rapid": [2026012746, 2026022741, 2026062741, 2026072745, 2026082745, 2026102740],
            "blitz": [2025122749, 2026012777, 2026022776, 2026062776, 2026072766, 2026102766],
        })),
        _ => None,
    }
}

/// The public reads about players: their games, the opening explorer, name search and FIDE.
pub(super) fn public_players(
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    // A player's games as PGN, as the Database page downloads them to prepare against them; a
    // player Lichess does not know is not found.
    if request.method == "GET"
        && request.header("accept") == Some("application/x-chess-pgn")
        && let Some(name) = request.path().strip_prefix("/api/games/user/")
    {
        return Some(if name.eq_ignore_ascii_case(SCOUTED) {
            kchess_testkit::respond(
                out,
                200,
                "application/x-chess-pgn",
                SCOUTED_GAMES.as_bytes(),
            )
        } else {
            not_found(out)
        });
    }
    // A followed player's games are public too: they have none.
    if request.method == "GET"
        && request.path().starts_with("/api/games/user/")
        && session.is_none()
    {
        return Some(ndjson(out));
    }
    // Name search is public: a few players whatever is typed, one of them online.
    // The opening explorer's Lichess database: a Crazyhouse position's drop, players rated 1600's
    // 1... d5 after 1. d4 (the computer playing like them asks for their band), or the usual 1. e4.
    if request.path() == "/explorer/lichess" {
        let crazyhouse = request
            .query_string()
            .split('&')
            .any(|pair| pair == "variant=crazyhouse");
        let after_d4 = request.query("fen").is_some_and(|fen| {
            fen.replace("%2F", "/")
                .starts_with("rnbqkbnr/pppppppp/8/8/3P4/")
        }) && request.query("ratings").as_deref() == Some("1600");
        let uci = if crazyhouse {
            "P@e3"
        } else if after_d4 {
            "d7d5"
        } else {
            "e2e4"
        };
        return Some(reply(
            out,
            &json!({
                "white": 70, "draws": 10, "black": 20,
                "moves": [{ "uci": uci, "white": 70, "draws": 10, "black": 20 }],
                "topGames": [], "recentGames": [],
            }),
        ));
    }
    if request.path() == "/api/player/autocomplete" {
        return Some(reply(
            out,
            &json!({ "result": [
                { "id": "magnuscarlsen", "name": "MagnusCarlsen", "title": "GM", "online": true },
                { "id": "magicmike", "name": "MagicMike" },
                { "id": "magnolia_77", "name": "Magnolia_77" },
            ] }),
        ));
    }
    // FIDE's players are public: a search lists the Erigaisis, Arjun's card and his history.
    if let Some(reply_to) = fide(request) {
        return Some(reply(out, &reply_to));
    }
    None
}

/// The public reads of who is online, the leaderboards and the showcase account.
pub(super) fn public_rankings(
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    // Presence is public: a row for each player asked about, as Lichess answers, none online but
    // `COMES_ONLINE_ON_WATCH` once it has come.
    if request.path() == "/api/users/status" {
        let asked = request.query("ids").unwrap_or_default().replace("%2C", ",");
        let rows: Vec<Value> = asked
            .split(',')
            .filter(|name| !name.is_empty())
            .map(|name| {
                let online = name.eq_ignore_ascii_case(COMES_ONLINE_ON_WATCH)
                    && COMES_ONLINE_ON_WATCH_NOW.load(Ordering::SeqCst);
                // The watched player is playing, which is all Watch needs to find their game.
                let playing = name.eq_ignore_ascii_case(WATCHED_PLAYER);
                json!({
                    "id": name.to_lowercase(), "name": name,
                    "online": online || playing, "playing": playing,
                })
            })
            .collect();
        return Some(reply(out, &json!(rows)));
    }
    // Leaderboards are public, so they are asked for without the login.
    if let Some(perf) = request.path().strip_prefix("/api/player/top/100/") {
        let user = |username: &str, title: Option<&str>, rating: u32, progress: i32| {
            json!({
                "username": username,
                "title": title,
                "perfs": { perf: { "rating": rating, "progress": progress } },
            })
        };
        return Some(reply(
            out,
            &json!({ "users": [
                user("FirstGm", Some("GM"), 3004, 3),
                user("Untitled", None, 2974, 16),
                user("SomeIm", Some("IM"), 2916, -8),
                user("SecondGm", Some("GM"), 2908, 0),
            ] }),
        ));
    }
    // A showcase account's profile, rating history and games are public, as on Lichess.
    if let Some(reply_to) = showcase_public(request.path()) {
        return Some(match reply_to {
            Showcase::Profile(name) => reply(out, &showcase_account(&name)),
            Showcase::History => reply(out, &showcase_history()),
            Showcase::Games(name) => {
                // The download's own login holds it: tests share the server, and several sign in
                // as the showcase player at once, each with its own `hold_games`.
                let mut games = showcase_games(&name);
                if let Some(session) = &session {
                    hold_games(session);
                    games.extend(session.lock().synced.clone());
                }
                ndjson_lines(out, &games)
            }
        });
    }
    None
}

/// The player whose games the Database page downloads, and their games.
pub const SCOUTED: &str = "Scouted_Player";
/// Their games as Lichess exports them with clocks and evals: both clocked, the first analysed.
pub const SCOUTED_GAMES: &str = "[Event \"Rated blitz game\"]\n[Date \"2026.11.02\"]\n\
     [White \"Scouted_Player\"]\n[Black \"Rival\"]\n[Result \"1-0\"]\n\
     [UTCDate \"2026.11.02\"]\n[UTCTime \"18:00:00\"]\n\
     [WhiteElo \"2210\"]\n[BlackElo \"2190\"]\n[TimeControl \"180+2\"]\n\n\
     1. e4 { [%eval 0.3] [%clk 0:03:00] } 1... c5 { [%eval 0.3] [%clk 0:03:00] } \
     2. Nf3 { [%eval 0.2] [%clk 0:02:55] } 1-0\n\n\n\
     [Event \"Rated blitz game\"]\n[Date \"2026.11.03\"]\n[White \"Rival\"]\n\
     [Black \"Scouted_Player\"]\n[Result \"0-1\"]\n[UTCDate \"2026.11.03\"]\n\
     [UTCTime \"18:00:00\"]\n[TimeControl \"180+2\"]\n\n\
     1. d4 { [%clk 0:03:00] } 1... Nf6 { [%clk 0:02:58] } 0-1\n\n\n";
