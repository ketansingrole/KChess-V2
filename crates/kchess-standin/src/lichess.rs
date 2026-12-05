//! A stand-in Lichess for the app's end-to-end tests and `cargo xtask bench`: one HTTP/1.1 server
//! on 127.0.0.1 for the whole process, which the core reaches through its test origin. Tests run side by side, so each one
//! that signs in (`Harness::signed_in`) has a `Session` of its own, told apart by its login.
//!
//! A request without a login is dropped unanswered: to every test that does not sign in, Lichess
//! cannot be reached, as if nothing listened.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use kchess_testkit::Request;
use serde_json::{Value, json};

const OPPONENT: &str = "Opponent";
const GAME: &str = "E2eGame1";
/// The game link the account makes.
pub const GAME_LINK: &str = "E2eLink1";
/// The correspondence game `Session::correspondence_turn` lists.
const CORRESPONDENCE_GAME: &str = "E2eCorr1";
const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/// Black answers White's moves from this line while the game follows it.
const REPLIES: [(&str, &str); 3] = [("e2e4", "e7e5"), ("g1f3", "b8c6"), ("f1c4", "g8f6")];
const KEEP_ALIVE: Duration = Duration::from_secs(5);

/// Frank's activity fails while this is set, and Racing Kings' leaderboard while the other is:
/// each for the one test that tries a failed load again, which sets it until it has seen the
/// failure. (Failing only the first request lost the failure whenever the page asked twice, a
/// later load replacing the failed one: Windows CI timed out waiting for Try again.) Only those
/// tests ask for frank or Racing Kings, so the process-wide switch is theirs alone.
pub static FRANK_FAILS: AtomicBool = AtomicBool::new(false);
pub static RACING_KINGS_FAILS: AtomicBool = AtomicBool::new(false);
/// How many analyses Lichess's engine host was asked for, as an engine registered there.
pub static ENGINE_ANALYSES: AtomicUsize = AtomicUsize::new(0);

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

/// What Lichess holds for one signed-in test.
#[derive(Default)]
pub struct Session {
    pub username: String,
    /// How many times the app opened the event stream, which brings games and challenges.
    pub streams: usize,
    /// How many of those streams the app is still reading. A request the app gave up on can
    /// still arrive late, so when a stream opened says less than whether it is still open.
    pub listening: usize,
    /// The login no longer works: its streams close and Lichess answers 401.
    pub revoked: bool,
    /// The login was granted before KChess asked for its newer permissions: `/api/token/test`
    /// lists only the first few.
    pub old_login: bool,
    /// A game is under way: reported on the event stream and in `account/playing`.
    pub game: bool,
    /// A correspondence game on the account's move is listed in `account/playing` too. The app
    /// leaves it there (a correspondence game opens only when picked), among the games in
    /// progress.
    pub correspondence_turn: bool,
    /// The moves played so far in that game, as its board stream opens with them.
    pub correspondence_moves: String,
    /// The game was started where the Board API cannot play it (`compat.board` false): its
    /// board stream answers 400, as Lichess does.
    pub elsewhere: bool,
    /// The account has years of history: ratings in every speed, a rating history and a few
    /// dozen synced games, for screenshots of the pages that show them.
    pub showcase: bool,
    /// The game's listing says the Board API can play it, but its board stream answers 400 (an
    /// open one ends).
    pub board_refused: bool,
    /// How many board streams were refused.
    pub refusals: usize,
    /// How many times the app opened the game's board stream.
    pub board_streams: usize,
    pub moves: Vec<String>,
    /// The game's Lichess variant key; standard when unset.
    pub variant: Option<&'static str>,
    /// The arena the game is played in, where the player may berserk; none for a lobby game.
    pub tournament: Option<&'static str>,
    /// The player went berserk: their clock is halved.
    pub berserked: bool,
    /// The game is against Lichess's computer at this level, which has no account.
    pub ai: Option<u8>,
    /// The game's board stream says it is correspondence: three days a move, no clock. (Its
    /// listing stays rapid, so it still comes to the board on its own.)
    pub correspondence: bool,
    /// Lichess's `status`, once the game has ended; `started` until then.
    pub finished: Option<&'static str>,
    pub winner: Option<&'static str>,
    /// Black offers a draw or a takeback.
    pub draw_offered: bool,
    pub takeback_offered: bool,
    /// The app's writes, in order ("POST /api/board/game/E2eGame1/move/e2e4").
    pub writes: Vec<String>,
    /// The games the account bookmarked, by id: the first two of the showcase's at first.
    pub bookmarks: Option<Vec<String>>,
    /// The account's private notes, newest first.
    pub notes: Vec<Value>,
    /// Events still to send on the account's event stream, in order (a challenge received).
    pub events: Vec<Value>,
    /// The challenge events sent on the account's event stream that the app has not accepted or
    /// declined. Lichess lists them (`GET /api/challenge`) and sends them again on every event
    /// stream that opens: the stream that took one may be a watcher the lobby then replaced,
    /// which leaves challenges to the lobby (Windows Stress, 2026-11-27).
    pub inbox: Vec<Value>,
    /// The account's game download waits until this is cleared: a sync still running.
    pub hold_games: bool,
    /// A study chapter's deletion waits until this is cleared, once recorded: Lichess still
    /// answering.
    pub hold_study_deletes: bool,
    /// The games the account's download sends (after the showcase's), as Lichess's export
    /// writes them (`set_up`); none for most tests.
    pub synced: Vec<Value>,
    /// `account/playing` waits until this is cleared: the check for a game in progress still
    /// running.
    pub hold_playing: bool,
    /// The check for a game in progress (`account/playing` without `nb`, as signing in asks) is
    /// answered 503: Lichess failing it.
    pub fail_check: bool,
    /// The check for a game in progress has been answered.
    pub checked: bool,
    /// A solved puzzle's result waits while this is set: Lichess still answering.
    pub hold_solves: bool,
    /// The engines registered on the account (`/api/external-engine`), as Lichess lists them.
    pub engines: Vec<Value>,
    /// The account is a member of `TEAM` and leads it.
    pub teams: bool,
    /// The other stand-in teams the account joined, and those it asked to join.
    pub joined_teams: Vec<String>,
    pub requested_teams: Vec<String>,
    /// The account is in kid mode.
    pub kid: bool,
    /// The bulk pairings the account scheduled, as Lichess lists them.
    pub bulks: Vec<Value>,
    /// The seconds after 2020-01-01 00:00:00 UTC at which the account's own studies last
    /// changed, as their `Last-Modified` says: long before this computer's clock.
    pub studies_edited: u32,
    /// The game plays this line by itself, one move every `LINE_MOVE_EVERY` from when its board
    /// stream opens, each stream from the start (`cargo xtask bench`): nobody moves.
    pub autoplay: Option<&'static [&'static str]>,
    /// Counts changes: a game stream sends the state again whenever this moves on.
    version: usize,
}

impl Session {
    /// The game changed: its streams send the new state.
    pub fn changed(&mut self) {
        self.version += 1;
    }
}

#[derive(Clone)]
pub struct Handle(Arc<Mutex<Session>>);

impl Handle {
    /// A test that fails while holding the session must not fail every test after it: the
    /// server is shared, so a poisoned lock is taken over as it is.
    pub fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A game starts while the app listens (a seek paired, a challenge accepted elsewhere): the
    /// account's event stream announces it, and its board stream plays it.
    pub fn start_game(&self) {
        let mut session = self.lock();
        session.game = true;
        session
            .events
            .push(json!({ "type": "gameStart", "game": summary(false, None) }));
        session.changed();
    }
}

struct Server {
    http: kchess_testkit::Server,
    next: AtomicUsize,
    /// By the code the sign-in returns with, which is also the end of the login.
    sessions: Mutex<HashMap<String, Handle>>,
    /// Seconds each player has played beyond `account`'s, by lowercase name (`play`).
    played: Mutex<HashMap<String, u64>>,
}

#[allow(
    clippy::expect_used,
    reason = "without a port there is no stand-in, and every test reaching it fails"
)]
fn server() -> &'static Server {
    static SERVER: OnceLock<Server> = OnceLock::new();
    SERVER.get_or_init(|| Server {
        http: kchess_testkit::Server::start(serve).expect("a port for Lichess"),
        next: AtomicUsize::new(0),
        sessions: Mutex::new(HashMap::new()),
        played: Mutex::new(HashMap::new()),
    })
}

/// `name` finishes a game of `seconds`: their profile's play time grows by it.
pub fn play(name: &str, seconds: u64) {
    *server()
        .played
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(name.to_lowercase())
        .or_default() += seconds;
}

/// The origin the core is pointed at.
pub fn base() -> String {
    server().http.base().to_string()
}

/// Every permission KChess asks Lichess for, comma-separated, as `/api/token/test` grants a
/// login made since they were all asked for (`grant_every_scope`).
static EVERY_SCOPE: OnceLock<String> = OnceLock::new();

/// The permissions KChess asks for (the core's `OAUTH_SCOPES`): the stand-in does not depend on
/// the core, so its user names them once before signing in.
pub fn grant_every_scope(scopes: &[&str]) {
    EVERY_SCOPE.get_or_init(|| scopes.join(","));
}

fn every_scope() -> String {
    EVERY_SCOPE.get().cloned().unwrap_or_default()
}

/// A new session, and the code that signs in to it.
pub fn session(username: &str, game: bool) -> (String, Handle) {
    let server = server();
    let code = server.next.fetch_add(1, Ordering::SeqCst).to_string();
    let session = Handle(Arc::new(Mutex::new(Session {
        username: username.to_string(),
        game,
        ..Session::default()
    })));
    server
        .sessions
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(code.clone(), session.clone());
    (code, session)
}

/// Return from the login page to the core's callback, as the browser does; `url` is the page the
/// core asked to open.
#[allow(
    clippy::expect_used,
    reason = "a test's step: a login the core cannot finish fails the test"
)]
pub fn return_from_login(url: &str, code: &str) {
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let param = |name: &str| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| value.replace("%3A", ":").replace("%2F", "/"))
        })
    };
    let redirect = param("redirect_uri").expect("the login's redirect");
    let state = param("state").expect("the login's state");
    let rest = redirect.trim_start_matches("http://");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut socket = TcpStream::connect(host).expect("the core's callback");
    write!(
        socket,
        "GET /{path}?code={code}&state={state} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .expect("the callback is written");
    // Read the page to its end, then hang up first, as a browser does: the core's callback
    // waits for that before it closes.
    let mut response = Vec::new();
    let mut chunk = [0u8; 1024];
    while !response_complete(&response) {
        match socket.read(&mut chunk) {
            Ok(read) if read > 0 => response.extend_from_slice(&chunk[..read]),
            _ => break,
        }
    }
}

/// Whether `response` holds a whole response: its head and the `Content-Length` bytes after it.
fn response_complete(response: &[u8]) -> bool {
    let Some(end) = response.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&response[..end]);
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    response.len() >= end + 4 + length
}

/// The session a request signs in as: the code its `Bearer lip_e2e_<code>` token was made from.
fn login(request: &Request) -> Option<String> {
    request
        .header("authorization")?
        .strip_prefix("Bearer lip_e2e_")
        .map(str::to_string)
}

fn serve(request: Request, out: &mut TcpStream) -> std::io::Result<()> {
    if let Some(answer) = token(&request, out) {
        return answer;
    }
    if let Some(answer) = engine_host(out, &request) {
        return answer;
    }
    let session = login(&request).and_then(|login| {
        let sessions = server()
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        sessions.get(&login).cloned()
    });
    if let Some(answer) = public_accounts(&request, out)
        .or_else(|| public_players(&request, session.as_ref(), out))
        .or_else(|| public_rankings(&request, session.as_ref(), out))
        .or_else(|| public_games(&request, out))
        .or_else(|| public_archives(&request, session.as_ref(), out))
        .or_else(|| public_broadcasts(&request, out))
        .or_else(|| public_events(&request, out))
    {
        return answer;
    }
    // Nobody signed in: no answer at all.
    let Some(session) = session else {
        unknown_path(&request);
        return Ok(());
    };
    signed_in(&request, &session, out)
}

/// A login's token, made from the code it signs in with.
fn token(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    if (request.method.as_str(), request.path()) == ("POST", "/api/token") {
        let code = request
            .body
            .split('&')
            .find_map(|pair| pair.strip_prefix("code="))
            .unwrap_or_default();
        return Some(reply(
            out,
            &json!({ "token_type": "Bearer", "access_token": format!("lip_e2e_{code}"), "expires_in": 31_536_000 }),
        ));
    }
    None
}

/// The public reads about accounts: which permissions logins have, the server's version, a
/// player's activity and profiles.
fn public_accounts(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    // Lichess says which permissions each login has, by the logins in the body: every one KChess
    // asks for, or the first few for a login granted before the rest were added.
    if (request.method.as_str(), request.path()) == ("POST", "/api/token/test") {
        let sessions = server()
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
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
    // A player's activity is public too: a few weeks of it, which each name staggers. Frank's
    // fails while `FRANK_FAILS` is set (a failed timeline tried again).
    if let Some(name) = request
        .path()
        .strip_prefix("/api/user/")
        .and_then(|rest| rest.strip_suffix("/activity"))
    {
        if name == "frank" && FRANK_FAILS.load(Ordering::SeqCst) {
            return Some(refuse(out, &json!({ "error": "Not now" })));
        }
        return Some(reply(out, &activity(name)));
    }
    // Profiles are public: many at once, by the comma-separated names in the body.
    if request.method == "POST" && request.path() == "/api/users" {
        let played = server()
            .played
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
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

/// The public reads about players: their games, the opening explorer, name search and FIDE.
fn public_players(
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
fn public_rankings(
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    // Presence is public: a row for each player asked about, as Lichess answers, none online but
    // `COMES_ONLINE` and `COMES_ONLINE_ON_WATCH` once each has come.
    if request.path() == "/api/users/status" {
        let asked = request.query("ids").unwrap_or_default().replace("%2C", ",");
        let rows: Vec<Value> = asked
            .split(',')
            .filter(|name| !name.is_empty())
            .map(|name| {
                let online = (name.eq_ignore_ascii_case(COMES_ONLINE)
                    && COMES_ONLINE_NOW.load(Ordering::SeqCst))
                    || (name.eq_ignore_ascii_case(COMES_ONLINE_ON_WATCH)
                        && COMES_ONLINE_ON_WATCH_NOW.load(Ordering::SeqCst));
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
    // Leaderboards are public, so they are asked for without the login. Racing Kings' fails
    // while `RACING_KINGS_FAILS` is set (a failed load tried again).
    if let Some(perf) = request.path().strip_prefix("/api/player/top/100/") {
        if perf == "racingKings" && RACING_KINGS_FAILS.load(Ordering::SeqCst) {
            return Some(refuse(out, &json!({ "error": "Not now" })));
        }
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

/// The public games and puzzles a link or anonymous training fetches.
fn public_games(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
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

/// TV, the tablebase, the social, tournament, team, Watch and broadcast reads, and the games
/// archives.
fn public_archives(
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    // Lichess TV is public: a Rapid game two moves in and an Atomic one at its start, each
    // channel's feed open until the app hangs up. Other channels and the channel list send
    // nothing, as a test of TV out of reach needs.
    // So are a puzzle race's results, every leaderboard's top ten and the tournaments' pages:
    // results, teams, games, a Swiss event and a player's arenas.
    // So are teams: finding them, and each one with its members and events, which say whether
    // the account asking is in it.
    if let Some(answer) = tv(out, request)
        .or_else(|| variant_tablebase(out, request))
        .or_else(|| social_public(request, out))
        .or_else(|| tournament_public(request, out))
        .or_else(|| team_public(request, session, out))
    {
        return Some(answer);
    }
    // Watch's other public reads: a player's game and its chat, streamers, simuls, a channel's other
    // games, the followed players' games and boards side by side.
    if let Some(answer) = watching(out, request) {
        return Some(answer);
    }
    // A broadcast's other public reads: the official list, a creator's, its players and team
    // standings, its games, and every live round at once.
    if let Some(answer) = broadcast_public(request, out) {
        return Some(answer);
    }
    // Broadcasts are public: a listing whose covers are KChess's icons, as Lichess names its
    // pictures (`image.lichess.org`, which the app reads here); and a tournament of two rounds,
    // which a round's link finds.
    // The broadcast games archive (`database.lichess.org/broadcast/`): one month of two games.
    if let Some(name) = request.path().strip_prefix("/database/broadcast/") {
        return Some(match master_archive(name) {
            Some(body) => kchess_testkit::respond(out, 200, "application/octet-stream", &body),
            None => not_found(out),
        });
    }
    // TCEC's latest release on GitHub, and its compact zip of engine games.
    if let Some(answer) = tcec_release(request.path()) {
        let (content_type, body) = answer;
        return Some(kchess_testkit::respond(out, 200, content_type, &body));
    }
    // Lichess's rated games (`database.lichess.org/standard/`): two months, each with one game
    // of two 2400s among weaker and faster ones.
    if let Some(name) = request.path().strip_prefix("/database/standard/") {
        return Some(match standard_archive(name) {
            Some(body) => kchess_testkit::respond(out, 200, "application/octet-stream", &body),
            None => not_found(out),
        });
    }
    None
}

/// The broadcasts' fixed pages: the listing, its covers, a tournament, its rounds and boards.
fn public_broadcasts(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    match (request.method.as_str(), request.path()) {
        ("GET", "/api/broadcast/top") => return Some(reply(out, &broadcast_listing())),
        ("GET", "/display") => {
            let cover: &[u8] = match request.query("path").as_deref() {
                Some("light.png") => include_bytes!("../../../apps/gpui/build/icon-light.png"),
                Some("dark.png") => include_bytes!("../../../apps/gpui/build/icon-dark.png"),
                _ => return Some(not_found(out)),
            };
            return Some(kchess_testkit::respond(out, 200, "image/png", cover));
        }
        ("GET", path) if path == format!("/api/broadcast/{BROADCAST_TOUR}") => {
            return Some(reply(
                out,
                &json!({
                    "tour": { "id": BROADCAST_TOUR, "name": "KChess Open", "teamTable": true },
                    "rounds": [
                        { "id": BROADCAST_ROUNDS[0], "name": "Round 1", "finished": true },
                        { "id": BROADCAST_ROUNDS[1], "name": "Round 2", "ongoing": true },
                    ],
                    "defaultRoundId": BROADCAST_ROUNDS[1],
                }),
            ));
        }
        ("GET", path)
            if BROADCAST_ROUNDS
                .iter()
                .any(|round| path == format!("/api/broadcast/-/-/{round}")) =>
        {
            let round = path.rsplit('/').next().unwrap_or_default();
            return Some(reply(
                out,
                &json!({ "tour": { "id": BROADCAST_TOUR }, "round": { "id": round } }),
            ));
        }
        // The finished first round has one board; the live one has none yet.
        ("GET", path) if path.starts_with("/api/stream/broadcast/round/") => {
            if path.contains(BROADCAST_ROUNDS[0]) {
                return Some(pgn(out, BROADCAST_BOARD));
            }
            return Some(pgn(out, ""));
        }
        _ => {}
    }
    None
}

/// The other fixed public pages: bots online, arenas, studies, and games Lichess has not got.
fn public_events(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    match (request.method.as_str(), request.path()) {
        // The bots online are public: two, one with a rating in each speed KChess plays.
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
        // Two more arenas, whose details each wait until a test lets them go.
        ("GET", path)
            if path == format!("/api/tournament/{HELD_ARENA}")
                || path == format!("/api/tournament/{HELD_ARENA_B}") =>
        {
            let (asked, released, id, name) = if path.ends_with(HELD_ARENA) {
                (
                    &HELD_ARENA_ASKED,
                    &HELD_ARENA_RELEASED,
                    HELD_ARENA,
                    "Late Arena",
                )
            } else {
                (
                    &HELD_ARENA_B_ASKED,
                    &HELD_ARENA_B_RELEASED,
                    HELD_ARENA_B,
                    "Second Arena",
                )
            };
            asked.store(true, Ordering::SeqCst);
            while !released.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            return Some(reply(
                out,
                &json!({
                    "id": id,
                    "fullName": name,
                    "clock": { "limit": 180, "increment": 0 },
                    "minutes": 30,
                    "nbPlayers": 1,
                    "secondsToStart": 300,
                    "standing": { "page": 1, "players": [] },
                }),
            ));
        }
        // A public arena about to start, which its link opens.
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
        // A public study's chapter, and the whole study (two chapters, the first answering).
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
        // Any other game is one Lichess has not got (a challenge's id, say): it exports nothing.
        ("POST", "/api/games/export/_ids") => return Some(pgn(out, "")),

        _ => {}
    }
    None
}

/// What a signed-in login asks for, past every public page.
fn signed_in(request: &Request, session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    if session.lock().revoked {
        return unauthorized(out);
    }
    if let Some(answer) = external_engines(out, request, session) {
        return answer;
    }
    if let Some(answer) = bulk_pairings(out, request, session) {
        return answer;
    }
    let path = request.path();
    if session.lock().showcase {
        let username = session.lock().username.clone();
        let name = username.to_lowercase();
        let user = format!("/api/user/{name}");
        if path == "/api/account" || path.to_lowercase() == user {
            return reply(out, &showcase_account(&username));
        }
        if path.to_lowercase() == format!("{user}/rating-history") {
            return reply(out, &showcase_history());
        }
        if path.to_lowercase() == format!("/api/games/user/{name}") {
            let mut games = showcase_games(&username);
            games.extend(session.lock().synced.clone());
            return ndjson_lines(out, &games);
        }
    }
    // The account trains in `TRAINED_THEME` too: a batch of one puzzle, numbered on each draw, and
    // each solve moves its rating by 7.
    if path == format!("/api/puzzle/batch/{TRAINED_THEME}") {
        if request.method == "POST" {
            while session.lock().hold_solves {
                std::thread::sleep(Duration::from_millis(5));
            }
            let sent: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let id = sent["solutions"][0]["id"].clone();
            return reply(
                out,
                &json!({ "rounds": [{ "id": id, "win": true, "ratingDiff": 7 }] }),
            );
        }
        static DRAWN: AtomicUsize = AtomicUsize::new(0);
        let drawn = DRAWN.fetch_add(1, Ordering::Relaxed);
        return reply(
            out,
            &json!({
                "puzzles": [{
                    "game": { "id": LINKED_GAME },
                    "puzzle": {
                        "id": format!("KcRa{drawn}"),
                        "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                        "lastMove": "g8f6",
                        "solution": ["h5f7"],
                        "rating": 1100,
                        "themes": [TRAINED_THEME],
                    },
                }],
                "glicko": { "rating": 1500.0, "deviation": 60.0 },
            }),
        );
    }
    if let Some(answered) = own_studies(session, request.method.as_str(), path, out) {
        return answered;
    }
    // The account's own profile, as anyone's: the Online page shows it with its rating history.
    let own = format!("/api/user/{}", session.lock().username.to_lowercase());
    if request.method == "GET" && path.to_lowercase() == own {
        let username = session.lock().username.clone();
        return reply(out, &account(&username));
    }
    if request.method == "GET" && path.to_lowercase() == format!("{own}/rating-history") {
        return reply(out, &json!([]));
    }
    if let Some(answer) = own_games(request, session, out)
        .or_else(|| own_challenges(request, session, out))
        .or_else(|| own_account(request, session, out))
    {
        return answer;
    }
    // The organiser's writes, recorded with what they send.
    social_signed(session, request, out)
        .or_else(|| organiser_write(session, request, out))
        .or_else(|| team_signed(session, request, out))
        .or_else(|| broadcast_write(session, request, out))
        .unwrap_or_else(|| {
            unknown_path(request);
            not_found(out)
        })
}

/// The account and its games: what it plays, its streams and its moves, seeks and arena joins.
fn own_games(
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
    let (first, seen, elsewhere) = {
        let mut session = session.lock();
        session.board_streams += 1;
        let refused = session.elsewhere || session.board_refused;
        (full(&session), session.version, refused)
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
    let mut seen = seen;
    let watched = session.clone();
    stream(
        out,
        vec![first],
        // Refusing the game later ends its open stream; the app's reconnect gets the 400.
        move || !watched.lock().board_refused,
        move |_| {
            let session = session.lock();
            (session.version != seen).then(|| {
                seen = session.version;
                state(&session)
            })
        },
    )
}

/// The account's challenges and the round's writes.
fn own_challenges(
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

/// The account's chats, crosstables, synced games and settings.
fn own_account(
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    Some(match (request.method.as_str(), path) {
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

/// When the account's own studies last changed, as Lichess's `Last-Modified` writes it.
fn studies_modified(session: &Session) -> String {
    let seconds = session.studies_edited;
    format!(
        "Wed, 01 Jan 2020 {:02}:{:02}:{:02} GMT",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The signed-in account's own studies: listed, exported whole or one at a time, asked when
/// each last changed (`HEAD`), and a chapter deleted. `None` for any other request.
fn own_studies(
    session: &Handle,
    method: &str,
    path: &str,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    Some(match (method, path) {
        ("GET", "/api/study/by/Tester") => ndjson_lines(
            out,
            &[
                json!({ "id": OWN_STUDIES[0], "name": "Tester's openings", "updatedAt": 1_700_000_000_000_i64 }),
                json!({ "id": OWN_STUDIES[1], "name": "Tester's endgames", "updatedAt": 1_700_000_000_000_i64 }),
            ],
        ),
        ("GET", "/api/study/by/Tester/export.pgn") => {
            session.lock().writes.push(format!("GET {path}"));
            let both = format!("{}\n\n\n{}", own_study(0), own_study(1));
            pgn(out, &both)
        }
        ("GET", p)
            if OWN_STUDIES
                .iter()
                .any(|id| p == format!("/api/study/{id}.pgn")) =>
        {
            let modified = {
                let mut session = session.lock();
                session.writes.push(format!("GET {p}"));
                studies_modified(&session)
            };
            let index = usize::from(p.contains(OWN_STUDIES[1]));
            let body = own_study(index);
            let head = kchess_testkit::sized_head(
                200,
                &[
                    ("Content-Type", "application/x-chess-pgn"),
                    ("Last-Modified", &modified),
                ],
                body.len(),
            );
            out.write_all(head.as_bytes())
                .and_then(|()| out.write_all(body.as_bytes()))
                .and_then(|()| kchess_testkit::answered(out))
        }
        // When the study last changed: 2020, unless a test moves it on.
        ("HEAD", p)
            if OWN_STUDIES
                .iter()
                .any(|id| p == format!("/api/study/{id}.pgn")) =>
        {
            let modified = {
                let mut session = session.lock();
                session.writes.push(format!("HEAD {p}"));
                studies_modified(&session)
            };
            let head = kchess_testkit::sized_head(200, &[("Last-Modified", &modified)], 0);
            out.write_all(head.as_bytes())
                .and_then(|()| kchess_testkit::answered(out))
        }
        ("DELETE", p) if p.starts_with("/api/study/") => {
            session.lock().writes.push(format!("DELETE {p}"));
            while session.lock().hold_study_deletes {
                std::thread::sleep(Duration::from_millis(5));
            }
            kchess_testkit::respond(out, 204, "text/plain", b"")
        }
        _ => return None,
    })
}

/// The connected account's email address.
pub const ACCOUNT_EMAIL: &str = "tester@example.org";

/// The account's game download waits while `hold_games` is set: a sync still running.
fn hold_games(session: &Handle) {
    while session.lock().hold_games {
        std::thread::sleep(Duration::from_millis(5));
    }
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

fn reply(out: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    kchess_testkit::json(out, 200, body)
}

fn refuse(out: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    kchess_testkit::json(out, 400, body)
}

fn unauthorized(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::json(out, 401, &json!({ "error": "No such token" }))
}

/// The month the broadcast games archive lists, and its games.
pub const MASTER_MONTH: &str = "2026-10";
pub const MASTER_GAMES: &str = "[Event \"Grand Open\"]\n[Date \"2026.10.04\"]\n\
     [White \"Firouzja, Alireza\"]\n[Black \"Caruana, Fabiano\"]\n[Result \"1-0\"]\n\
     [WhiteElo \"2760\"]\n[BlackElo \"2790\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n\
     [Event \"Grand Open\"]\n[Date \"2026.10.05\"]\n[White \"Caruana, Fabiano\"]\n\
     [Black \"Firouzja, Alireza\"]\n[Result \"1/2-1/2\"]\n\n1. d4 d5 1/2-1/2\n";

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

/// A file of the broadcast games archive: its list of months, their digests, or a month's games
/// packed as the archive packs them.
fn master_archive(name: &str) -> Option<Vec<u8>> {
    use sha2::Digest as _;
    let file = format!("lichess_db_broadcast_{MASTER_MONTH}.pgn.zst");
    let month = || {
        ruzstd::encoding::compress_to_vec(
            MASTER_GAMES.as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        )
    };
    if name == "list.txt" {
        Some(format!("https://database.lichess.org/broadcast/{file}\n").into_bytes())
    } else if name == "sha256sums.txt" {
        let digest = kchess_delta::hex(&sha2::Sha256::digest(month()));
        Some(format!("{digest}  {file}\n").into_bytes())
    } else if name == file {
        Some(month())
    } else {
        None
    }
}

/// The engine games of TCEC's release: a standard competition game, and a Chess960 one that
/// only the zip's other files hold.
pub const TCEC_GAME: &str = "[Event \"TCEC Season 29 - Superfinal\"]\n[Date \"2026.05.30\"]\n\
     [White \"Stockfish dev\"]\n[Black \"LCZero 0.32\"]\n[Result \"1-0\"]\n\n\
     1. d4 {book} Nf6 2. c4 e6 1-0\n\n";
const TCEC_FRC: &str = "[Event \"TCEC FRC 7\"]\n[Date \"2026.03.01\"]\n[White \"Fischer\"]\n\
     [Black \"Random\"]\n[Result \"0-1\"]\n\n1. e4 e5 0-1\n\n";

/// TCEC's compact zip: every game, then the standard competitions' and Chess960's files.
#[allow(clippy::expect_used, reason = "a zip written to memory")]
fn tcec_zip() -> Vec<u8> {
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for (name, text) in [
        ("TCEC-everything.pgn", format!("{TCEC_GAME}{TCEC_FRC}")),
        (
            "TCEC-everything-compet-traditional.pgn",
            TCEC_GAME.to_string(),
        ),
        ("TCEC-everything-compet-frc.pgn", TCEC_FRC.to_string()),
    ] {
        writer.start_file(name, options).expect("starts a file");
        writer.write_all(text.as_bytes()).expect("writes it");
    }
    writer.finish().expect("finishes").into_inner()
}

/// What the stand-in for TCEC's GitHub releases answers at `path`: the latest release, with the
/// zip's digest, or the zip.
fn tcec_release(path: &str) -> Option<(&'static str, Vec<u8>)> {
    use sha2::Digest as _;
    const TAG: &str = "S29-final";
    const ASSET: &str = "TCEC-everything-compact.zip";
    if path == "/tcec/latest" {
        let digest = kchess_delta::hex(&sha2::Sha256::digest(tcec_zip()));
        let answer = json!({
            "tag_name": TAG,
            "assets": [{ "name": ASSET, "digest": format!("sha256:{digest}") }],
        });
        return Some(("application/json", answer.to_string().into_bytes()));
    }
    (path == format!("/tcec/download/{TAG}/{ASSET}")).then(|| ("application/zip", tcec_zip()))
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
fn social_public(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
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
fn social_signed(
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

/// The months of Lichess's rated games the stand-in lists, newest first.
pub const STANDARD_MONTHS: [&str; 2] = ["2026-10", "2026-09"];

/// A month of Lichess's rated games: a blitz game of two 2400s (kept at 2400), a bullet game of
/// two 2500s and a rapid game of two 1900s (both left out).
fn standard_games(month: &str) -> String {
    let date = month.replace('-', ".");
    let game = |white: &str, black: &str, elo: u32, control: &str, result: &str| {
        format!(
            "[Event \"Rated game\"]\n[Date \"{date}.03\"]\n[UTCDate \"{date}.03\"]\n[White \"{white}\"]\n\
             [Black \"{black}\"]\n[Result \"{result}\"]\n[WhiteElo \"{elo}\"]\n\
             [BlackElo \"{elo}\"]\n[TimeControl \"{control}\"]\n\n1. e4 e5 {result}\n\n"
        )
    };
    [
        game(&format!("Strong {month}"), "Rival", 2450, "180+2", "1-0"),
        game("Fast", "Faster", 2500, "60+0", "0-1"),
        game("Club", "Player", 1900, "600+0", "1/2-1/2"),
    ]
    .concat()
}

/// A file of Lichess's archive of rated games: its list of months, their digests, or a month's
/// games packed as the archive packs them.
fn standard_archive(name: &str) -> Option<Vec<u8>> {
    use sha2::Digest as _;
    let file = |month: &str| format!("lichess_db_standard_rated_{month}.pgn.zst");
    let packed = |month: &str| {
        ruzstd::encoding::compress_to_vec(
            standard_games(month).as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        )
    };
    if name == "list.txt" {
        let list: String = STANDARD_MONTHS
            .iter()
            .map(|month| format!("https://database.lichess.org/standard/{}\n", file(month)))
            .collect();
        return Some(list.into_bytes());
    }
    if name == "sha256sums.txt" {
        let sums: String = STANDARD_MONTHS
            .iter()
            .map(|month| {
                let digest = kchess_delta::hex(&sha2::Sha256::digest(packed(month)));
                format!("{digest}  {}\n", file(month))
            })
            .collect();
        return Some(sums.into_bytes());
    }
    STANDARD_MONTHS
        .iter()
        .find(|month| name == file(month))
        .map(|month| packed(month))
}

/// What a benchmark (`cargo xtask bench`) plays against the stand-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// `Bench` is signed in; nothing happens.
    Idle,
    /// `Bench` has a game under way, which plays `line` by itself.
    Game,
    /// Every Lichess TV feed plays `line` from the usual start.
    Tv,
}

/// The account a benchmark signs in as, with the code `apps/gpui/src/bench.rs` returns from the
/// login page with.
pub const BENCH_USERNAME: &str = "Bench";
const BENCH_CODE: &str = "bench";

/// How often a scripted line moves: the benchmark's line lasts its warm-up and a 30 s run.
pub const LINE_MOVE_EVERY: Duration = Duration::from_millis(1500);

/// The line a TV feed plays, when a benchmark asks for it.
static TV_LINE: Mutex<Option<&'static [(&'static str, &'static str)]>> = Mutex::new(None);

/// Sets the stand-in up for one benchmark scenario, playing `line` (UCI moves, each with the FEN
/// it reaches), and returns its origin: `Bench` signs in with the code the benchmark's login
/// returns, replacing an earlier scenario's session.
pub fn bench(script: Script, line: &'static [(&'static str, &'static str)]) -> String {
    let moves: &'static [&'static str] = Box::leak(
        line.iter()
            .map(|(uci, _)| *uci)
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );
    let session = Handle(Arc::new(Mutex::new(Session {
        username: BENCH_USERNAME.to_string(),
        game: script == Script::Game,
        autoplay: (script == Script::Game).then_some(moves),
        ..Session::default()
    })));
    let server = server();
    server
        .sessions
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(BENCH_CODE.to_string(), session);
    *TV_LINE.lock().unwrap_or_else(PoisonError::into_inner) =
        (script == Script::Tv).then_some(line);
    server.http.base().to_string()
}

/// A TV feed playing `line` from the usual start, one move every `LINE_MOVE_EVERY` from when it
/// opens.
fn tv_line(
    out: &mut TcpStream,
    id: &str,
    players: Value,
    line: &'static [(&'static str, &'static str)],
) -> std::io::Result<()> {
    let featured = json!({
        "t": "featured",
        "d": { "id": id, "orientation": "white", "players": players, "fen": START_FEN },
    });
    let since = Instant::now();
    stream(
        out,
        vec![featured],
        || true,
        move |sent| line_tv_next(line, sent, since),
    )
}

/// A scripted game's state after `plies` moves of `line`, `elapsed` into it: each side's clock
/// (`full`'s ten minutes and five seconds a move) has run for its own moves.
fn line_state(line: &[&str], plies: usize, elapsed: Duration) -> Value {
    let every = LINE_MOVE_EVERY.as_millis() as u64;
    let spent = |side: usize| {
        let moves = (plies + 1 - side) / 2;
        (moves as u64 * every).min(elapsed.as_millis() as u64)
    };
    let increment = |side: usize| ((plies + 1 - side) / 2) as u64 * 5_000;
    json!({
        "type": "gameState",
        "moves": line[..plies].join(" "),
        "wtime": 600_000 - spent(0) + increment(0),
        "btime": 600_000 - spent(1) + increment(1),
        "winc": 5_000,
        "binc": 5_000,
        "status": "started"
    })
}

/// A scripted game's next state on a board stream opened at `since`, once its time has come
/// (`sent` lines so far, `gameFull` first).
fn line_game_next(line: &[&str], sent: usize, since: Instant) -> Option<Value> {
    let plies = sent;
    (plies <= line.len() && since.elapsed() >= LINE_MOVE_EVERY * plies as u32)
        .then(|| line_state(line, plies, since.elapsed()))
}

/// A scripted TV game's next move on a feed opened at `since`, once its time has come (`sent`
/// lines so far, `featured` first): each side's clock loses a second a move.
fn line_tv_next(line: &[(&str, &str)], sent: usize, since: Instant) -> Option<Value> {
    let ply = sent;
    (ply >= 1 && ply <= line.len() && since.elapsed() >= LINE_MOVE_EVERY * ply as u32).then(|| {
        let (uci, fen) = line[ply - 1];
        let seconds = |side: usize| 600 - ((ply + 1 - side) / 2) as u64;
        json!({
            "t": "fen",
            "d": { "fen": fen, "lm": uci, "wc": seconds(0), "bc": seconds(1) }
        })
    })
}

/// The requests the stand-in has no answer for, as "GET /api/…", which a benchmark reports.
static UNKNOWN: Mutex<std::collections::BTreeSet<String>> =
    Mutex::new(std::collections::BTreeSet::new());

fn unknown_path(request: &Request) {
    UNKNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(format!("{} {}", request.method, request.path()));
}

/// Every request so far the stand-in had no answer for.
pub fn unknown() -> Vec<String> {
    UNKNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .cloned()
        .collect()
}

fn not_found(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::json(out, 404, &json!({ "error": "Not found" }))
}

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

fn sent(request: &Request) {
    let line = format!(
        "{} {} {}",
        request.method,
        request.path(),
        request.body.trim()
    );
    WATCH_SENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(line.trim_end().to_string());
}

/// The lines of `WATCH_SENT` that contain `text`.
pub fn watch_sent(text: &str) -> Vec<String> {
    WATCH_SENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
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
fn watching(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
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
        && TV_LINE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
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
/// Lichess's Antichess tablebase: taking the last piece wins for the side left with none.
fn variant_tablebase(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    (request.path() == "/tablebase/antichess").then(|| {
        reply(
            out,
            &json!({ "category": "loss", "dtz": -1,
                     "moves": [{ "uci": "a1h1", "category": "win", "dtz": 1 }] }),
        )
    })
}

/// The username a test login belongs to (`lip_e2e_<code>`).
fn login_owner(token: &str) -> Option<String> {
    let code = token.strip_prefix("lip_e2e_")?;
    let sessions = server()
        .sessions
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let owner = sessions.get(code)?.lock().username.clone();
    Some(owner)
}

/// Form text as sent, decoded.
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

/// The account's bulk pairings: scheduled between the players whose logins it sends (paired at
/// once unless `pairAt` says later), listed, cancelled, their clocks started and their games
/// downloaded; and a game's clocks started with both players' logins. Each write is kept.
fn bulk_pairings(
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
            .filter_map(|name| login_owner(&request.query(name)?))
            .collect();
        session
            .lock()
            .writes
            .push(format!("POST {game} start-clocks {}", players.join(" ")));
        return Some(reply(out, &json!({ "ok": true })));
    }
    let rest = path.strip_prefix("/api/bulk-pairing")?;
    // The players' names first: the organiser is one of them, and its session is locked below.
    let players: Vec<(String, String)> = form_value(&request.body, "players")
        .unwrap_or_default()
        .split(',')
        .filter_map(|pair| {
            let (white, black) = pair.split_once(':')?;
            Some((
                login_owner(white).unwrap_or_default().to_lowercase(),
                login_owner(black).unwrap_or_default().to_lowercase(),
            ))
        })
        .collect();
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

/// Lichess's engine host, which takes no login: no work waits for an engine served from here,
/// and an engine registered on Lichess analyses any position as 1. e4 e5 at +0.35.
fn engine_host(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    let path = request
        .path()
        .strip_prefix("/engine/api/external-engine/")?;
    if (request.method.as_str(), path) == ("POST", "work") {
        return Some(kchess_testkit::respond(out, 204, "text/plain", b""));
    }
    path.strip_suffix("/analyse")?;
    ENGINE_ANALYSES.fetch_add(1, Ordering::SeqCst);
    let report = |depth: u32| {
        json!({
            "time": depth * 100, "depth": depth, "nodes": depth * 100_000,
            "pvs": [{ "depth": depth, "cp": 35, "moves": ["e2e4", "e7e5"] }],
        })
    };
    Some(ndjson_lines(out, &[report(12), report(26)]))
}

/// The engines registered on the account: listed, registered, renamed and deleted, each change
/// kept among its writes.
fn external_engines(
    out: &mut TcpStream,
    request: &Request,
    session: &Handle,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let rest = path.strip_prefix("/api/external-engine")?;
    let id = rest.strip_prefix('/').unwrap_or_default().to_string();
    let mut session = session.lock();
    let answer = match (request.method.as_str(), id.is_empty()) {
        ("GET", true) => reply(out, &json!(session.engines)),
        ("POST", true) => {
            let sent: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let engine = json!({
                "id": format!("eei_e2e{}", session.engines.len() + 1),
                "name": sent["name"], "maxThreads": sent["maxThreads"], "maxHash": sent["maxHash"],
                "variants": sent["variants"], "providerData": sent["providerData"],
                "clientSecret": "ees_e2e", "userId": session.username.to_lowercase(),
            });
            session.engines.push(engine.clone());
            session.writes.push(format!("POST {path}"));
            reply(out, &engine)
        }
        ("PUT", false) => {
            let sent: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let Some(engine) = session.engines.iter_mut().find(|engine| engine["id"] == id) else {
                return Some(not_found(out));
            };
            engine["name"] = sent["name"].clone();
            let engine = engine.clone();
            session.writes.push(format!("PUT {path} {}", sent["name"]));
            reply(out, &engine)
        }
        ("DELETE", false) => {
            session.engines.retain(|engine| engine["id"] != id);
            session.writes.push(format!("DELETE {path}"));
            reply(out, &json!({ "ok": true }))
        }
        ("GET", false) => match session.engines.iter().find(|engine| engine["id"] == id) {
            Some(engine) => reply(out, engine),
            None => not_found(out),
        },
        _ => return None,
    };
    Some(answer)
}

fn tv(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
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
        if let Some(line) = *TV_LINE.lock().unwrap_or_else(PoisonError::into_inner) {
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

/// The game a Lichess link in the analysis board's import names, and its PGN.
pub const LINKED_GAME: &str = "kchessE2";
/// A game whose export is held until `HELD_GAME_RELEASED` (one test uses it).
pub const HELD_GAME: &str = "kchessH1";
pub static HELD_GAME_ASKED: AtomicBool = AtomicBool::new(false);
pub static HELD_GAME_RELEASED: AtomicBool = AtomicBool::new(false);
/// A public study, the chapter its link names, and one in a variant the board cannot play.
pub const ARENA: &str = "kcArena1";
/// The writes of the events the test account organises (`BATTLE`'s, `SWISS`'s and a new Swiss
/// event of its team), recorded with their bodies and answered as Lichess does; None for another
/// request.
fn organiser_write(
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

/// The public tournament routes `serve` answers, or None for another path.
fn tournament_public(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    Some(match (request.method.as_str(), request.path()) {
        // A finished arena of 30 players: its results, a page of 25 at a time, and its games.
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
        // A team battle the test account made, before it starts, and its teams.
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
        // A running Swiss event the test account made, its results and its report file.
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
        // The arenas `ORGANISER` played and made.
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
fn team_public(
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
fn team_signed(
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

/// A finished arena of 30 players, with results and games.
pub const DONE_ARENA: &str = "kcDoneA1";
/// A team battle the test account (`Tester`) made, not yet started.
pub const BATTLE: &str = "kcBattle";
/// A running Swiss event of `kc-club` the test account made.
pub const SWISS: &str = "kcSwiss1";
/// A player whose arenas played and made are listed.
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

/// `DONE_ARENA` as a list sends it.
fn done_arena_listed() -> Value {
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
        // As Lichess sends it: each team `[name, flair]`, and the account's own battle teams.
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
/// An arena whose details are held until `HELD_ARENA_RELEASED` (one test uses it).
pub const HELD_ARENA: &str = "kcHeldA1";
pub static HELD_ARENA_ASKED: AtomicBool = AtomicBool::new(false);
pub static HELD_ARENA_RELEASED: AtomicBool = AtomicBool::new(false);
pub const HELD_ARENA_B: &str = "kcHeldA2";
pub static HELD_ARENA_B_ASKED: AtomicBool = AtomicBool::new(false);
pub static HELD_ARENA_B_RELEASED: AtomicBool = AtomicBool::new(false);
/// A player only one test follows, online once `COMES_ONLINE_NOW` is set.
pub const COMES_ONLINE: &str = "Ollie";
pub static COMES_ONLINE_NOW: AtomicBool = AtomicBool::new(false);
/// `COMES_ONLINE` for the one test of Watch's followed players, online once its switch is set.
pub const COMES_ONLINE_ON_WATCH: &str = "Wanda";
pub static COMES_ONLINE_ON_WATCH_NOW: AtomicBool = AtomicBool::new(false);
pub const STUDY: &str = "kcStudy1";
pub const STUDY_CHAPTER: &str = "kcChap01";
pub const VARIANT_STUDY: &str = "kcStudy2";
/// The signed-in account's own studies, two chapters each.
pub const OWN_STUDIES: [&str; 2] = ["kcOwnSt1", "kcOwnSt2"];

/// The account's own study `index`, as Lichess exports it: each chapter names its study.
fn own_study(index: usize) -> String {
    let (id, name) = [
        (OWN_STUDIES[0], "Tester's openings"),
        (OWN_STUDIES[1], "Tester's endgames"),
    ][index];
    (1..=2)
        .map(|chapter| {
            format!(
                "[Event \"{name}: Chapter {chapter}\"]\n[StudyName \"{name}\"]\n\
                 [ChapterName \"Chapter {chapter}\"]\n\
                 [Site \"https://lichess.org/study/{id}/kcChap0{chapter}\"]\n\n1. e4 *"
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n\n")
}
const STUDY_PGN: &str = "[Event \"KChess study: Queen's Gambit\"]\n[ChapterName \"Queen's Gambit\"]\n\
[Orientation \"black\"]\n\n1. d4 d5 2. c4 e6 { Declined } *\n\n\n\
[Event \"KChess study: Second\"]\n\n1. e4 *\n\n\n";
/// Lichess's featured broadcasts (`/api/broadcast/top`): two live, two coming up, four finished.
fn broadcast_listing() -> Value {
    let now = now_ms() as i64;
    let hour = 3_600_000;
    let entry = |tour: &str, name: &str, cover: Option<&str>, round: Value| {
        let image = cover.map(|cover| {
            format!(
                "https://image.lichess.org/display?fmt=png&h=400&op=thumbnail&path={cover}&w=800"
            )
        });
        json!({
            "tour": {
                "id": tour,
                "name": name,
                "image": image,
                "info": { "players": "Carlsen, Nakamura, Firouzja, Caruana" },
            },
            "round": round,
        })
    };
    let round = |id: &str, name: &str, state: Value| {
        let mut round = json!({ "id": id, "name": name });
        if let (Some(round), Some(state)) = (round.as_object_mut(), state.as_object()) {
            round.extend(state.clone());
        }
        round
    };
    let past: Vec<Value> = [
        "Spring Blitz",
        "City Championship",
        "Women's Open",
        "Club Rapid",
    ]
    .iter()
    .enumerate()
    .map(|(index, name)| {
        entry(
            &format!("kcPast{index:02}"),
            name,
            (index % 2 == 0).then_some(if index % 4 == 0 {
                "dark.png"
            } else {
                "light.png"
            }),
            round(
                &format!("kcPastR{index}"),
                "Round 9",
                json!({ "finished": true, "finishedAt": now - (index as i64 + 1) * 24 * hour }),
            ),
        )
    })
    .collect();
    json!({
        "active": [
            entry(BROADCAST_TOUR, "KChess Open", Some("light.png"),
                round(BROADCAST_ROUNDS[1], "Round 2", json!({ "ongoing": true, "startsAt": now - hour }))),
            entry("kcTour02", "Lakeside Rapid", Some("dark.png"),
                round("kcRound3", "Round 5", json!({ "ongoing": true, "startsAt": now - 2 * hour }))),
        ],
        "upcoming": [
            entry("kcTour03", "Autumn Classic", Some("dark.png"),
                round("kcRound4", "Round 1", json!({ "startsAt": now + 3 * hour }))),
            entry("kcTour04", "Junior Masters", None,
                round("kcRound5", "Round 1", json!({ "startsAt": now + 26 * hour }))),
        ],
        "past": { "currentPageResults": past },
    })
}

/// The broadcast a pasted lichess.org/broadcast link opens, and its two rounds.
pub const BROADCAST_TOUR: &str = "kcTour01";
pub const BROADCAST_ROUNDS: [&str; 2] = ["kcRound1", "kcRound2"];
/// The first round's one board.
pub const BROADCAST_BOARD: &str = "[Event \"KChess Open\"]\n[White \"Ada\"]\n[Black \"Bo\"]\n\
[Result \"*\"]\n[ChapterURL \"https://lichess.org/broadcast/kchess-open/round-1/kcRound1/kcBoard1\"]\n\n\
1. e4 e5 2. Nf3 *\n\n\n";
/// The theme anonymous training draws puzzles in (each one Qxf7#).
pub const TRAINED_THEME: &str = "mateIn1";
/// The puzzle a pasted lichess.org/training link opens.
pub const LINKED_PUZZLE: &str = "KcPz1";
const LINKED_PGN: &str = "[Event \"Rated rapid game\"]\n[Site \"https://lichess.org/kchessE2\"]\n\
[White \"alice\"]\n[Black \"Tester\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 1-0\n";

fn pgn(out: &mut TcpStream, body: &str) -> std::io::Result<()> {
    kchess_testkit::respond(out, 200, "application/x-chess-pgn", body.as_bytes())
}

fn ndjson(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::ndjson(out, &[])
}

fn ndjson_lines(out: &mut TcpStream, lines: &[Value]) -> std::io::Result<()> {
    kchess_testkit::ndjson(out, lines)
}

/// An ndjson stream: `first`'s lines at once, then `next`'s whenever it has one, with keep-alives
/// in between, until the app hangs up or `open` says it is over.
fn stream(
    out: &mut TcpStream,
    first: Vec<Value>,
    open: impl Fn() -> bool,
    next: impl FnMut(usize) -> Option<Value>,
) -> std::io::Result<()> {
    kchess_testkit::ndjson_stream(out, first, KEEP_ALIVE, open, next)
}

fn account(username: &str) -> Value {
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

fn summary(elsewhere: bool, variant: Option<&str>) -> Value {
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

/// A showcase account: rated in every speed, Blitz climbing.
fn showcase_account(username: &str) -> Value {
    let perf = |games: u32, rating: u32, prog: i32| json!({ "games": games, "rating": rating, "rd": 55, "prog": prog });
    json!({
        "id": username.to_lowercase(),
        "username": username,
        "createdAt": 1_600_000_000_000u64,
        "seenAt": now_ms(),
        "perfs": {
            "bullet": perf(412, 1302, -6),
            "blitz": perf(2870, 1445, 41),
            "rapid": perf(560, 1538, 12),
            "classical": perf(55, 1610, 0),
            "puzzle": perf(1240, 1820, 18),
        },
        "count": { "all": 3897, "rated": 3810, "win": 2014, "loss": 1779, "draw": 104 },
        "playTime": { "total": 4_200_000, "tv": 0 }
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// A pseudo-random walk, the same every run: two years of a rating, ending at `end`.
fn walk(seed: u64, points: usize, end: i64, spread: i64) -> Vec<i64> {
    let mut state = seed;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((state >> 33) % 1000) as i64
    };
    let mut ratings = vec![end];
    for _ in 1..points {
        let last = *ratings.last().unwrap_or(&end);
        ratings.push(last - (next() * spread / 1000 - spread / 2) - 1);
    }
    ratings.reverse();
    ratings
}

/// Lichess's rating history: one series per speed, a point a few days apart.
fn showcase_history() -> Value {
    let today = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date();
    let series = |name: &str, seed: u64, points: usize, end: i64, every: i64| {
        let ratings = walk(seed, points, end, 34);
        let points: Vec<Value> = ratings
            .iter()
            .enumerate()
            .filter_map(|(index, rating)| {
                let back = jiff::Span::new().days((points - 1 - index) as i64 * every);
                let day = today.checked_sub(back).ok()?;
                Some(json!([day.year(), day.month() - 1, day.day(), rating]))
            })
            .collect();
        json!({ "name": name, "points": points })
    };
    json!([
        series("Bullet", 7, 60, 1302, 12),
        series("Blitz", 11, 240, 1445, 3),
        series("Rapid", 13, 90, 1538, 8),
        series("Classical", 17, 12, 1610, 60),
        series("Puzzles", 19, 120, 1820, 6),
    ])
}

/// The account's latest games, newest first: mostly Blitz, a few Rapid, all openings sound.
/// A finished game of `account`'s against Bob from the set-up position `fen`, as Lichess's export
/// writes it: with White when `white`, its moves `sans` and its `winner` (none a draw).
pub fn set_up(
    id: &str,
    account: &str,
    white: bool,
    fen: &str,
    sans: &str,
    winner: Option<&str>,
) -> Value {
    let result = match winner {
        Some("white") => "1-0",
        Some(_) => "0-1",
        None => "1/2-1/2",
    };
    let you = json!({ "user": { "name": account, "id": account.to_lowercase() }, "rating": 1500 });
    let bob = json!({ "user": { "name": "Bob", "id": "bob" }, "rating": 1500 });
    let (players, names) = if white {
        (json!({ "white": you, "black": bob }), (account, "Bob"))
    } else {
        (json!({ "white": bob, "black": you }), ("Bob", account))
    };
    // Numbered as PGN numbers them, from move 1 with the side to move in `fen`.
    let black_first = fen.contains(" b ");
    let movetext: Vec<String> = sans
        .split_whitespace()
        .enumerate()
        .map(|(ply, san)| {
            let ply = ply + usize::from(black_first);
            match (ply % 2, ply) {
                (0, _) => format!("{}. {san}", ply / 2 + 1),
                (_, 1) if black_first => format!("1... {san}"),
                _ => san.to_string(),
            }
        })
        .collect();
    let mut game = json!({
        "id": id, "rated": false, "variant": "fromPosition", "speed": "blitz", "perf": "blitz",
        "createdAt": 1_761_091_200_000_i64, "lastMoveAt": 1_761_091_260_000_i64,
        "status": if winner.is_some() { "mate" } else { "draw" },
        "players": players, "initialFen": fen, "moves": sans,
        "pgn": format!(
            "[White \"{}\"]\n[Black \"{}\"]\n[Result \"{result}\"]\n[SetUp \"1\"]\n\
             [FEN \"{fen}\"]\n\n{} {result}\n",
            names.0,
            names.1,
            movetext.join(" ")
        ),
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    game
}

/// The showcase account's opponents, in turn.
const OPPONENTS: [&str; 12] = [
    "yrod_doma",
    "lore_puli",
    "Ohnooob",
    "khoinguyen2602",
    "PawnStormer",
    "quiet_bishop",
    "Mirela_K",
    "endgame_enjoyer",
    "TacticalTom",
    "zugzwang42",
    "Nadia_R",
    "knightrider77",
];
/// The showcase games' openings: their moves, ECO code and name, in turn.
const LINES: [(&str, &str, &str); 4] = [
    (
        "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7",
        "C84",
        "Ruy Lopez: Closed",
    ),
    (
        "d4 d5 c4 e6 Nc3 Nf6 Bg5 Be7 e3 O-O",
        "D53",
        "Queen's Gambit Declined",
    ),
    (
        "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 a6",
        "B90",
        "Sicilian Defense: Najdorf",
    ),
    (
        "e4 e6 d4 d5 Nc3 Bb4 e5 c5 a3 Bxc3+",
        "C18",
        "French Defense: Winawer",
    ),
];
/// The showcase account's 40 games, newest first, against a dozen opponents in four openings.
fn showcase_games(username: &str) -> Vec<Value> {
    let now = now_ms();
    let user = json!({ "name": username, "id": username.to_lowercase() });
    (0..40u64)
        .map(|index| showcase_game(&user, index, now))
        .collect()
}

/// The showcase account's game `index`, played by `user` some hours before `now`.
fn showcase_game(user: &Value, index: u64, now: u64) -> Value {
    const HOUR: u64 = 3_600_000;
    let opponent = OPPONENTS[index as usize % OPPONENTS.len()];
    let (moves, eco, opening) = LINES[index as usize % LINES.len()];
    let white = index.is_multiple_of(2);
    let outcome = [1, 0, 1, 2, 1, 0, 1, 1, 0, 1][index as usize % 10];
    let mine = 1445 - index as i64 * 3;
    let theirs = mine + [12, -30, 5, 44, -8, 21, -15, 3, 60, -22][index as usize % 10];
    let diff = match outcome {
        1 => 6,
        0 => -6,
        _ => 0,
    };
    let me = json!({ "user": user, "rating": mine - diff, "ratingDiff": diff });
    let them = json!({
        "user": { "name": opponent, "id": opponent.to_lowercase() },
        "rating": theirs,
        "ratingDiff": -diff,
    });
    let winner = match (outcome, white) {
        (2, _) => None,
        (1, true) | (0, false) => Some("white"),
        _ => Some("black"),
    };
    let rapid = index % 5 == 4;
    let created = now - (index * 7 + 2) * HOUR;
    let mut game = json!({
        "id": format!("Show{index:04}"),
        "rated": true,
        "variant": "standard",
        "speed": if rapid { "rapid" } else { "blitz" },
        "perf": if rapid { "rapid" } else { "blitz" },
        "createdAt": created,
        "lastMoveAt": created + 600_000,
        "status": if outcome == 2 { "draw" } else if index.is_multiple_of(3) { "mate" } else { "resign" },
        "players": if white {
            json!({ "white": me, "black": them })
        } else {
            json!({ "white": them, "black": me })
        },
        "opening": { "eco": eco, "name": opening, "ply": 10 },
        "moves": moves,
        "clock": if rapid {
            json!({ "initial": 600, "increment": 0, "totalTime": 600 })
        } else {
            json!({ "initial": 180, "increment": 2, "totalTime": 260 })
        },
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    // `pgnInJson`, as the export sends it: the moves numbered, under the players' tags.
    let result = match winner {
        Some("white") => "1-0",
        Some(_) => "0-1",
        None => "1/2-1/2",
    };
    let (white_name, black_name) = if white {
        (user["name"].as_str().unwrap_or_default(), opponent)
    } else {
        (opponent, user["name"].as_str().unwrap_or_default())
    };
    let movetext: Vec<String> = moves
        .split_whitespace()
        .enumerate()
        .map(|(ply, san)| {
            if ply % 2 == 0 {
                format!("{}. {san}", ply / 2 + 1)
            } else {
                san.to_string()
            }
        })
        .collect();
    game["pgn"] = json!(format!(
        "[White \"{white_name}\"]\n[Black \"{black_name}\"]\n[Result \"{result}\"]\n\n{} {result}\n",
        movetext.join(" ")
    ));
    game
}

enum Showcase {
    Profile(String),
    History,
    Games(String),
}

/// What a public request asks of a showcase account, if it names one.
fn showcase_public(path: &str) -> Option<Showcase> {
    let lower = path.to_lowercase();
    let (name, kind) = if let Some(rest) = lower.strip_prefix("/api/games/user/") {
        (rest.to_string(), 2)
    } else {
        let rest = lower.strip_prefix("/api/user/")?;
        match rest.split_once('/') {
            None => (rest.to_string(), 0),
            Some((name, "rating-history")) => (name.to_string(), 1),
            Some(_) => return None,
        }
    };
    let sessions = server()
        .sessions
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let username = sessions.values().find_map(|session| {
        let session = session.lock();
        (session.showcase && session.username.to_lowercase() == name)
            .then(|| session.username.clone())
    })?;
    Some(match kind {
        0 => Showcase::Profile(username),
        1 => Showcase::History,
        _ => Showcase::Games(username),
    })
}

/// The broadcast the official list names.
pub const OFFICIAL_TOUR: &str = "kcOfTour";
/// The creator whose broadcasts a search ("@name") lists, a page at a time.
pub const BROADCAST_CREATOR: &str = "kcCreator";
/// The player of `BROADCAST_TOUR` found by their FIDE id.
pub const BROADCAST_PLAYER: &str = "1503014";

/// The public broadcast routes `serve` answers, each recorded (`watch_sent`), or None for
/// another path.
fn broadcast_public(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    let path = request.path();
    let tour = format!("/broadcast/{BROADCAST_TOUR}");
    let answer = match (request.method.as_str(), path) {
        ("GET", "/api/broadcast") => ndjson_lines(
            out,
            &[json!({
                "tour": { "id": OFFICIAL_TOUR, "name": "KChess Official" },
                "rounds": [{ "id": "kcOffR01", "name": "Round 1", "ongoing": true }],
            })],
        ),
        ("GET", p) if p.starts_with("/api/broadcast/by/") => {
            let page: u32 = request
                .query("page")
                .and_then(|page| page.parse().ok())
                .unwrap_or(1);
            let name = p.trim_start_matches("/api/broadcast/by/");
            reply(
                out,
                &json!({
                    "currentPage": page,
                    "nbPages": 2,
                    "currentPageResults": [
                        { "tour": { "id": format!("kcByPg0{page}"), "name": format!("{name}'s Open {page}") } },
                    ],
                }),
            )
        }
        ("GET", p) if p == format!("{tour}/players") => reply(
            out,
            &json!([
                { "name": "Ada", "fideId": 1503014, "fed": "NOR", "rating": 2800, "title": "GM",
                  "score": 1.5, "played": 2, "rank": 1 },
                { "name": "Bo", "fed": "SWE", "rating": 2650, "score": 0.5, "played": 2, "rank": 2 },
            ]),
        ),
        ("GET", p) if p == format!("{tour}/players/{BROADCAST_PLAYER}") => reply(
            out,
            &json!({
                "name": "Ada", "fideId": 1503014, "title": "GM", "rating": 2800, "score": 1.5,
                "played": 2,
                "games": [
                    { "round": BROADCAST_ROUNDS[0], "id": "kcBoard1",
                      "opponent": { "name": "Bo", "rating": 2650 }, "color": "white",
                      "points": "1" },
                ],
            }),
        ),
        ("GET", p) if p == format!("{tour}/teams/standings") => reply(
            out,
            &json!([
                { "name": "KChess Club", "mp": 4, "gp": 6.5, "averageRating": 2400,
                  "matches": [{}, {}] },
            ]),
        ),
        ("GET", p)
            if p == format!("/api/broadcast/{BROADCAST_TOUR}.pgn")
                || BROADCAST_ROUNDS
                    .iter()
                    .any(|round| p == format!("/api/broadcast/round/{round}.pgn")) =>
        {
            pgn(out, BROADCAST_BOARD)
        }
        // Every live round at once: each game names its round, as Lichess's feed does.
        ("GET", p) if p.starts_with("/api/stream/broadcast/tour/") => pgn(
            out,
            &BROADCAST_BOARD.replacen(
                "[Result",
                &format!(
                    "[BroadcastURL \"https://lichess.org/broadcast/kchess-open/round-2/{}\"]\n[Result",
                    BROADCAST_ROUNDS[1]
                ),
                1,
            ),
        ),
        _ => return None,
    };
    sent(request);
    Some(answer)
}

/// The organiser's broadcast routes, as the signed-in account: its rounds (`BROADCAST_TOUR`'s
/// live one), and its writes, recorded with what they send.
fn broadcast_write(
    session: &Handle,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let round = |id: &str| {
        json!({
            "round": { "id": id, "name": "Round 2", "ongoing": true },
            "tour": { "id": BROADCAST_TOUR, "name": "KChess Open" },
            "study": { "writeable": true },
        })
    };
    if request.method == "GET" && path == "/api/broadcast/my-rounds" {
        session.lock().writes.push(format!("GET {path}"));
        return Some(ndjson_lines(out, &[round(BROADCAST_ROUNDS[1])]));
    }
    let organised = path == "/broadcast/new"
        || path.starts_with(&format!("/broadcast/{BROADCAST_TOUR}/"))
        || path.starts_with("/broadcast/round/")
        || path.starts_with("/api/broadcast/round/");
    if request.method != "POST" || !organised {
        return None;
    }
    session
        .lock()
        .writes
        .push(format!("POST {path} {}", request.body.trim()));
    Some(if path == "/broadcast/new" {
        reply(
            out,
            &json!({ "tour": { "id": BROADCAST_TOUR, "name": "KChess Open" }, "rounds": [] }),
        )
    } else if path.ends_with("/edit") && !path.contains("/round/") || path.ends_with("/reset") {
        reply(out, &json!({ "ok": true }))
    } else if path.ends_with("/push") {
        reply(
            out,
            &json!({ "games": [{ "tags": { "White": "White" }, "moves": 3 }] }),
        )
    } else {
        reply(out, &round(BROADCAST_ROUNDS[1]))
    })
}

#[cfg(test)]
mod tests;
