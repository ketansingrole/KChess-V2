use std::io::{Read, Write};
use std::net::TcpStream;

use serde_json::Value;

use super::{Lichess, response_complete};

fn ask(lichess: &Lichess, request: &str, login: Option<&str>, body: &str) -> String {
    let host = lichess.base().trim_start_matches("http://");
    let mut socket = TcpStream::connect(host).unwrap();
    let authorization = login.map_or(String::new(), |code| {
        format!("Authorization: Bearer lip_e2e_{code}\r\n")
    });
    write!(
        socket,
        "{request} HTTP/1.1\r\nHost: {host}\r\n{authorization}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = Vec::new();
    let mut chunk = [0u8; 1024];
    while !response_complete(&response) {
        let read = socket.read(&mut chunk).unwrap();
        assert!(read > 0, "the stand-in hung up early");
        response.extend_from_slice(&chunk[..read]);
    }
    let text = String::from_utf8_lossy(&response).into_owned();
    text.split_once("\r\n\r\n").unwrap().1.to_string()
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn each_stand_in_keeps_its_own_logins_and_players() {
    let first = Lichess::start(&["board:play", "puzzle:read"]).unwrap();
    let second = Lichess::start(&[]).unwrap();
    assert_ne!(first.base(), second.base());
    let (code, _session) = first.session("Alice", false);
    let token = format!("lip_e2e_{code}");
    let granted = json(&ask(&first, "POST /api/token/test", None, &token));
    assert_eq!(granted[&token]["scopes"], "board:play,puzzle:read");
    let elsewhere = json(&ask(&second, "POST /api/token/test", None, &token));
    assert_eq!(elsewhere[&token], Value::Null);

    first.play("Alice", 60);
    let played = |lichess: &Lichess| {
        json(&ask(lichess, "POST /api/users", None, "Alice"))[0]["playTime"]["total"].clone()
    };
    assert_eq!(played(&first), 360_060);
    assert_eq!(played(&second), 360_000);
}

#[test]
fn each_stand_in_reports_only_the_requests_it_had_no_answer_for() {
    let first = Lichess::start(&[]).unwrap();
    let second = Lichess::start(&[]).unwrap();
    let (code, _session) = first.session("Alice", false);
    let answer = ask(&first, "GET /api/nowhere", Some(&code), "");
    assert_eq!(json(&answer)["error"], "Not found");
    assert_eq!(first.unknown(), ["GET /api/nowhere"]);
    assert!(second.unknown().is_empty());
}

#[test]
fn the_benchmark_line_reaches_a_position_for_every_move() {
    let line = &kchess_domain::training::openings::RUY_LOPEZ_CHIGORIN;
    let positions = super::bench::line_positions(line);
    assert_eq!(positions.len(), line.len());
    assert_eq!(
        positions[8],
        (
            "e1g1",
            "r1bqkb1r/1ppp1ppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQ1RK1 b kq - 3 5"
        )
    );
    assert_eq!(
        positions[23],
        (
            "c5d4",
            "r1b2rk1/2q1bppp/p2p1n2/np2p3/3pP3/2P2N1P/PPBN1PP1/R1BQR1K1 w - - 0 13"
        )
    );
}
