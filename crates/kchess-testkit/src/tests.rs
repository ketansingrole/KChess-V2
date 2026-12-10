use std::io::{Read, Write};
use std::net::TcpStream;

use crate::{Server, respond};

fn connect(server: &Server) -> TcpStream {
    TcpStream::connect(server.base().trim_start_matches("http://")).expect("connects")
}

fn body_of(mut socket: TcpStream) -> String {
    let mut answer = Vec::new();
    let mut chunk = [0u8; 256];
    loop {
        let text = String::from_utf8_lossy(&answer).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|length| length.parse::<usize>().ok())
                .expect("a sized answer");
            if body.len() >= length {
                return body.to_string();
            }
        }
        let read = socket.read(&mut chunk).expect("reads the answer");
        assert_ne!(read, 0, "the answer ended early: {text}");
        answer.extend_from_slice(&chunk[..read]);
    }
}

fn exchange(server: &Server, request: &str) -> String {
    let mut socket = connect(server);
    socket.write_all(request.as_bytes()).expect("sends");
    body_of(socket)
}

fn echo() -> Server {
    Server::start(|request, out| {
        respond(
            out,
            200,
            "text/plain",
            format!("{} {}", request.path(), request.body).as_bytes(),
        )
    })
    .expect("starts")
}

#[test]
fn the_server_reads_a_chunked_body_whole_before_answering() {
    let server = echo();
    let answer = exchange(
        &server,
        "POST /moves HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ne2e4\r\n5\r\n e7e5\r\n0\r\n\r\n",
    );
    assert_eq!(answer, "/moves e2e4 e7e5");
}

#[test]
fn the_server_reads_a_sized_body_sent_after_its_head() {
    let server = echo();
    let mut socket = connect(&server);
    socket
        .write_all(b"POST /game HTTP/1.1\r\nContent-Length: 4\r\n\r\n")
        .expect("sends the head");
    socket.write_all(b"d2d4").expect("sends the body");
    assert_eq!(body_of(socket), "/game d2d4");
}

#[test]
fn a_dropped_server_stops_listening() {
    let server = echo();
    let address = server.base().trim_start_matches("http://").to_string();
    drop(server);
    assert!(TcpStream::connect(address).is_err());
}
