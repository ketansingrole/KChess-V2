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

fn ago(seconds: f64) -> Instant {
    Instant::now() - Duration::from_secs_f64(seconds)
}

