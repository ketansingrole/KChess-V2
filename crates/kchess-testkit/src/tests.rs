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

async fn scripted(steps: fn() -> Vec<crate::loopback::Step>) -> tokio::net::TcpStream {
    use tokio::io::AsyncWriteExt;
    let fixture = crate::loopback::serve(move |_| crate::loopback::Reply::Script(steps())).await;
    let mut socket = tokio::net::TcpStream::connect(fixture.base.trim_start_matches("http://"))
        .await
        .expect("connects");
    socket
        .write_all(b"GET /file HTTP/1.1\r\n\r\n")
        .await
        .expect("sends");
    socket
}

#[tokio::test]
async fn a_script_that_closes_ends_the_answer_where_it_stops() {
    use tokio::io::AsyncReadExt;
    let mut socket = scripted(|| {
        vec![
            crate::loopback::Step::Send(
                b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf".to_vec(),
            ),
            crate::loopback::Step::Close,
        ]
    })
    .await;
    let mut answer = Vec::new();
    socket
        .read_to_end(&mut answer)
        .await
        .expect("reads to the close");
    assert!(answer.ends_with(b"\r\n\r\nhalf"), "{answer:?}");
}

#[tokio::test]
async fn a_script_that_stalls_keeps_the_connection_open_and_silent() {
    use tokio::io::AsyncReadExt;
    let mut socket = scripted(|| {
        vec![
            crate::loopback::Step::Send(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n".to_vec()),
            crate::loopback::Step::Stall,
        ]
    })
    .await;
    let mut head = vec![0u8; 39];
    socket.read_exact(&mut head).await.expect("reads the head");
    let more = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        socket.read(&mut [0u8; 1]),
    )
    .await;
    assert!(more.is_err(), "the stalled answer went on: {more:?}");
}
