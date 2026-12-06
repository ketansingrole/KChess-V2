use super::bench::{BENCH_CODE, line_game_next, line_state, line_tv_next};
use super::*;
use std::io::{BufRead, BufReader};
use std::time::Instant;

/// A line of three plies, each with the position it reaches.
const LINE: [(&str, &str); 3] = [
    (
        "e2e4",
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
    ),
    (
        "e7e5",
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
    ),
    (
        "g1f3",
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
    ),
];
const MOVES: [&str; 3] = ["e2e4", "e7e5", "g1f3"];

/// One request to the stand-in at `base`, signed in as the benchmark's login: the status line
/// and the body.
fn request(base: &str, method: &str, path: &str, body: &str) -> (String, String) {
    let signed = format!("Authorization: Bearer lip_e2e_{BENCH_CODE}\r\n");
    request_with(base, method, path, body, &signed)
}

/// One request with the `extra` header lines, which may sign it in or not.
fn request_with(base: &str, method: &str, path: &str, body: &str, extra: &str) -> (String, String) {
    let mut socket = TcpStream::connect(base.trim_start_matches("http://")).unwrap();
    write!(
        socket,
        "{method} {path} HTTP/1.1\r\nHost: lichess\r\n{extra}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    // The head, then the body its length gives; the stand-in waits for us to hang up.
    let mut reader = BufReader::new(socket);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        // A stand-in that hangs up without an answer fails here rather than spinning.
        assert!(
            reader.read_line(&mut line).unwrap() > 0,
            "{path}: no answer"
        );
        if line == "\r\n" {
            break;
        }
        head.push_str(&line);
    }
    let reply = Request::from_head(&format!("GET / HTTP/1.1\r\n{head}")).unwrap();
    let mut body = vec![0; reply.content_length()];
    reader.read_exact(&mut body).unwrap();
    let status = head.lines().next().unwrap().to_string();
    (status, String::from_utf8(body).unwrap())
}

fn get_json(base: &str, path: &str) -> Value {
    let (status, body) = request(base, "GET", path, "");
    assert_eq!(status, "HTTP/1.1 200 OK", "{path}");
    serde_json::from_str(&body).unwrap()
}

/// A stream from the stand-in: its first `lines` ndjson lines.
fn stream_lines(base: &str, path: &str, lines: usize) -> Vec<Value> {
    let mut socket = TcpStream::connect(base.trim_start_matches("http://")).unwrap();
    write!(
        socket,
        "GET {path} HTTP/1.1\r\nAuthorization: Bearer lip_e2e_{BENCH_CODE}\r\n\r\n"
    )
    .unwrap();
    let mut reader = BufReader::new(socket);
    let mut found = Vec::new();
    while found.len() < lines {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0, "{path} ended");
        if line.trim_start().starts_with('{') {
            found.push(serde_json::from_str(line.trim()).unwrap());
        }
    }
    found
}

/// The benchmark's scripts, one after another as `cargo xtask bench` runs its scenarios: each
/// signs `Bench` in with the benchmark's code, and only the game's starts a game. They share the
/// process's stand-in, so they run in one test.
#[test]
fn each_benchmark_script_signs_bench_in_and_plays_its_part() {
    let base = bench(Script::Idle, &LINE);
    let (status, token) = request(&base, "POST", "/api/token", "code=bench&verifier=x");
    assert_eq!(status, "HTTP/1.1 200 OK");
    let token: Value = serde_json::from_str(&token).unwrap();
    assert_eq!(token["access_token"], format!("lip_e2e_{BENCH_CODE}"));
    assert_eq!(get_json(&base, "/api/account")["username"], BENCH_USERNAME);
    // Its own profile, which the Online page shows.
    assert_eq!(
        get_json(&base, "/api/user/bench")["username"],
        BENCH_USERNAME
    );
    assert_eq!(get_json(&base, "/api/user/Bench/rating-history"), json!([]));
    let (status, profile) = request_with(&base, "GET", "/api/user/Bench", "", "");
    assert_eq!(status, "HTTP/1.1 200 OK", "read without signing in");
    assert_eq!(
        serde_json::from_str::<Value>(&profile).unwrap()["username"],
        BENCH_USERNAME
    );
    assert_eq!(
        get_json(&base, "/api/account/playing")["nowPlaying"],
        json!([])
    );
    // What it has no answer for is listed for the benchmark's report.
    let (status, _) = request(&base, "GET", "/api/no/such/thing", "");
    assert_eq!(status, "HTTP/1.1 404 Not Found");
    assert!(unknown().contains(&"GET /api/no/such/thing".to_string()));

    let base = bench(Script::Game, &LINE);
    let playing = get_json(&base, "/api/account/playing");
    assert_eq!(playing["nowPlaying"][0]["gameId"], GAME);
    let start = stream_lines(&base, "/api/stream/event", 1);
    assert_eq!(start[0]["type"], "gameStart");
    assert_eq!(start[0]["game"]["gameId"], GAME);
    let full = stream_lines(&base, &format!("/api/board/game/stream/{GAME}"), 1);
    assert_eq!(full[0]["type"], "gameFull");
    assert_eq!(full[0]["white"]["name"], BENCH_USERNAME);
    assert_eq!(full[0]["state"]["moves"], "");

    let base = bench(Script::Tv, &LINE);
    assert_eq!(
        get_json(&base, "/api/account/playing")["nowPlaying"],
        json!([])
    );
    let featured = stream_lines(&base, "/api/tv/feed", 1);
    assert_eq!(featured[0]["t"], "featured");
    assert_eq!(featured[0]["d"]["fen"], START_FEN);
    // The Watch page opens Top rated first, which plays the line too.
    let best = stream_lines(&base, "/api/tv/best/feed", 1);
    assert_eq!(best[0]["d"]["id"], TV_FEATURED);
    assert_eq!(
        get_json(&base, &format!("/api/game/{TV_FEATURED}/chat")),
        json!({ "lines": [] })
    );
    assert_eq!(best[0]["d"]["fen"], START_FEN);
}

#[test]
fn each_side_s_clock_runs_for_its_own_moves() {
    let start = line_state(&MOVES, 0, Duration::ZERO);
    assert_eq!(start["moves"], "");
    assert_eq!(
        (start["wtime"].as_u64(), start["btime"].as_u64()),
        (Some(600_000), Some(600_000))
    );
    // Three plies: White has moved twice and Black once, each gaining the increment.
    let later = line_state(&MOVES, 3, Duration::from_secs(10));
    assert_eq!(later["moves"], "e2e4 e7e5 g1f3");
    assert_eq!(later["wtime"], 600_000 - 3_000 + 10_000);
    assert_eq!(later["btime"], 600_000 - 1_500 + 5_000);
    assert_eq!(later["status"], "started");
    // A clock never runs for longer than the game has.
    let early = line_state(&MOVES, 3, Duration::from_secs(2));
    assert_eq!(early["wtime"], 600_000 - 2_000 + 10_000);
}

fn ago(seconds: f64) -> Instant {
    Instant::now() - Duration::from_secs_f64(seconds)
}

#[test]
fn the_game_moves_once_its_time_has_come() {
    let first = line_game_next(&MOVES, 1, ago(2.0)).unwrap();
    assert_eq!(first["moves"], "e2e4");
    assert!(line_game_next(&MOVES, 2, ago(2.0)).is_none());
    assert_eq!(
        line_game_next(&MOVES, 3, ago(5.0)).unwrap()["moves"],
        MOVES.join(" ")
    );
    assert!(line_game_next(&MOVES, 4, ago(100.0)).is_none());
}

#[test]
fn the_tv_game_moves_once_its_time_has_come() {
    let first = line_tv_next(&LINE, 1, ago(2.0)).unwrap();
    assert_eq!(first["t"], "fen");
    assert_eq!(first["d"]["fen"], LINE[0].1);
    assert_eq!(first["d"]["lm"], "e2e4");
    assert_eq!(
        (first["d"]["wc"].as_u64(), first["d"]["bc"].as_u64()),
        (Some(599), Some(600))
    );
    let third = line_tv_next(&LINE, 3, ago(5.0)).unwrap();
    assert_eq!(
        (third["d"]["wc"].as_u64(), third["d"]["bc"].as_u64()),
        (Some(598), Some(599))
    );
    assert!(line_tv_next(&LINE, 2, ago(2.0)).is_none());
    assert!(line_tv_next(&LINE, 4, ago(100.0)).is_none());
}
