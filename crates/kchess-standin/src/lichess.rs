//! A stand-in Lichess for the app's end-to-end tests and `cargo xtask bench`: one HTTP/1.1 server
//! on 127.0.0.1 for the whole process, which the core reaches through its test origin. Tests run side by side, so each one
//! that signs in (`Harness::signed_in`) has a `Session` of its own, told apart by its login.
//!
//! A request without a login is dropped unanswered: to every test that does not sign in, Lichess
//! cannot be reached, as if nothing listened.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use kchess_testkit::Request;
use serde_json::{Value, json};

mod account;
mod archives;
mod bench;
mod board;
mod broadcasts;
mod engines;
mod players;
mod showcase;
mod social;
mod studies;
mod teams;
mod tournaments;
mod watch;

pub use account::ACCOUNT_EMAIL;
pub use archives::{MASTER_GAMES, MASTER_MONTH, STANDARD_MONTHS, TCEC_GAME};
pub use bench::{BENCH_USERNAME, LINE_MOVE_EVERY, Script, bench};
pub use broadcasts::{
    BROADCAST_BOARD, BROADCAST_CREATOR, BROADCAST_PLAYER, BROADCAST_ROUNDS, BROADCAST_TOUR,
    OFFICIAL_TOUR,
};
pub use engines::ENGINE_ANALYSES;
pub use players::{FIDE_PLAYER, SCOUTED, SCOUTED_GAMES};
pub use showcase::set_up;
pub use social::{
    HELD_GAME, HELD_GAME_ASKED, HELD_GAME_RELEASED, LINKED_GAME, LINKED_PUZZLE, RACE, REPLAYED,
    RIVAL, RUNNING_RACE, TRAINED_THEME,
};
pub use studies::{OWN_STUDIES, STUDY, STUDY_CHAPTER, VARIANT_STUDY};
pub use teams::{HOPEFUL, MEMBERS, OPEN_TEAM, QUIET_TEAM, TEAM};
pub use tournaments::{ARENA, BATTLE, DONE_ARENA, ORGANISER, SWISS, SWISS_TRF};
pub use watch::{
    COMES_ONLINE_ON_WATCH, COMES_ONLINE_ON_WATCH_NOW, FOLLOWED_GAME, FOLLOWED_PAIR, IDLE_PLAYER,
    MORE_GAMES, SIMUL_GAME, SIMUL_HOST, STREAMED_GAME, STREAMER, THINKING_GAME, TV_ATOMIC,
    TV_BLITZ, TV_BULLET, TV_CLASSICAL, TV_CLASSICAL_EXPORTED, TV_FEATURED, TV_RAPID, WATCHED_GAME,
    WATCHED_PLAYER, watch_sent,
};

use account::{account, own_account, public_accounts};
use archives::public_archives;
use board::{own_challenges, own_games, summary};
use broadcasts::{broadcast_write, public_broadcasts};
use engines::{engine_host, external_engines};
use players::{public_players, public_rankings};
use showcase::{showcase_account, showcase_games, showcase_history};
use social::{public_games, social_signed};
use studies::own_studies;
use teams::team_signed;
use tournaments::{bulk_pairings, organiser_write, public_events};

const OPPONENT: &str = "Opponent";
const GAME: &str = "E2eGame1";
/// The game link the account makes.
pub const GAME_LINK: &str = "E2eLink1";
/// The correspondence game `Session::correspondence_turn` lists.
pub const CORRESPONDENCE_GAME: &str = "E2eCorr1";
const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const KEEP_ALIVE: Duration = Duration::from_secs(5);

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
    /// The game's players' room, as Lichess keeps it: each line `(user, text)`, in order. Its
    /// chat answers with them all; its board stream sends each as it is said (`Handle::say`).
    pub chat: Vec<(String, String)>,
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
        kchess_host::lock(&self.0)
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

    /// `user` says `text` in the game's players' room: Lichess keeps it, so a read of the chat
    /// answers with it, and its board stream sends it as a `chatLine`.
    pub fn say(&self, user: &str, text: &str) {
        let mut session = self.lock();
        session.chat.push((user.to_string(), text.to_string()));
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
    *kchess_host::lock(&server().played)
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
    kchess_host::lock(&server.sessions).insert(code.clone(), session.clone());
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
        let sessions = kchess_host::lock(&server().sessions);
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

fn reply(out: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    kchess_testkit::json(out, 200, body)
}

fn refuse(out: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    kchess_testkit::json(out, 400, body)
}

fn unauthorized(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::json(out, 401, &json!({ "error": "No such token" }))
}

/// The requests the stand-in has no answer for, as "GET /api/…", which a benchmark reports.
static UNKNOWN: Mutex<std::collections::BTreeSet<String>> =
    Mutex::new(std::collections::BTreeSet::new());

fn unknown_path(request: &Request) {
    kchess_host::lock(&UNKNOWN).insert(format!("{} {}", request.method, request.path()));
}

/// Every request so far the stand-in had no answer for.
pub fn unknown() -> Vec<String> {
    kchess_host::lock(&UNKNOWN).iter().cloned().collect()
}

fn not_found(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::json(out, 404, &json!({ "error": "Not found" }))
}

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

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

#[cfg(test)]
mod tests;
