//! A scripted HTTP/1.1 server on 127.0.0.1 for the tests of the core's web clients: every
//! response closes its connection once the client hangs up, and a body can stream in chunks or
//! wait on a gate. The Chess.com client's tests serve through it, and the Lichess fixtures
//! (`lichess_http`) the Lichess service's and `kchess-core`'s, so a change to it runs them all.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_core_base::loopback::close_after_client;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};

/// One request the fixture received.
pub use kchess_testkit::Request;

/// How the fixture answers one request.
pub enum Reply {
    /// Status, JSON body.
    Json(u16, String),
    /// Status, content type, body.
    Text(u16, &'static str, String),
    /// Status, extra headers, body.
    WithHeaders(u16, Vec<(&'static str, String)>, String),
    /// Status, extra headers, a body of raw bytes (a compressed answer).
    Bytes(u16, Vec<(&'static str, String)>, Vec<u8>),
    /// 200 NDJSON, sent chunk by chunk as the sender provides them; the body ends when the sender
    /// is dropped.
    Stream(mpsc::UnboundedReceiver<String>),
    /// A chunked response with a specified status and content type.
    StreamText(u16, &'static str, mpsc::UnboundedReceiver<String>),
    /// Waits until the gate opens, then answers with the inner reply.
    Gated(watch::Receiver<bool>, Box<Reply>),
    /// Never answers.
    Hang,
}

type Handler = Box<dyn FnMut(&Request) -> Reply + Send>;

/// How long a test waits for a request before it fails: a ceiling for a request that never
/// comes, not a pause, so it can be generous. A loaded Windows runner filtering 127.0.0.1 took
/// over 5 s to deliver one (`explorer_assistance.rs`).
pub const REQUEST_WAIT: Duration = Duration::from_secs(30);

/// A running fixture: its origin, and every request it has received, in arrival order.
pub struct Fixture {
    pub base: String,
    /// Every request so far; a waiter wakes on each one.
    seen: Arc<watch::Sender<Vec<Request>>>,
}

impl Fixture {
    pub fn requests(&self) -> Vec<Request> {
        self.seen.borrow().clone()
    }

    /// Waits until the requests so far satisfy `done`, and returns them. Fails the test after
    /// `REQUEST_WAIT`, naming `what` and the requests that did come, so a test never carries on
    /// in a state it did not set up.
    pub async fn wait_for(&self, what: &str, done: impl FnMut(&[Request]) -> bool) -> Vec<Request> {
        self.wait_for_within(REQUEST_WAIT, what, done).await
    }

    /// `wait_for` with its own limit.
    pub async fn wait_for_within(
        &self,
        limit: Duration,
        what: &str,
        mut done: impl FnMut(&[Request]) -> bool,
    ) -> Vec<Request> {
        let mut seen = self.seen.subscribe();
        match tokio::time::timeout(limit, seen.wait_for(|requests| done(requests))).await {
            Ok(Ok(requests)) => requests.clone(),
            _ => {
                let paths: Vec<String> = self.requests().iter().map(|r| r.target.clone()).collect();
                panic!("timed out after {limit:?} waiting for {what}; requested: {paths:?}")
            }
        }
    }

    /// Waits until `path` has been requested `count` times, and returns those requests; fails the
    /// test if it never is (see `wait_for`).
    pub async fn requested(&self, path: &str, count: usize) -> Vec<Request> {
        let to = |requests: &[Request]| -> Vec<Request> {
            requests
                .iter()
                .filter(|seen| seen.path() == path)
                .cloned()
                .collect()
        };
        let what = format!("{count} request(s) to {path}");
        to(&self
            .wait_for(&what, |requests| to(requests).len() >= count)
            .await)
    }

    /// The requests whose path is `path`.
    pub fn to(&self, path: &str) -> Vec<Request> {
        self.requests()
            .into_iter()
            .filter(|seen| seen.path() == path)
            .collect()
    }
}

/// Serve `handler` on a free loopback port until the test ends.
pub async fn serve<F>(handler: F) -> Fixture
where
    F: FnMut(&Request) -> Reply + Send + 'static,
{
    serve_boxed(Box::new(handler)).await
}

/// `serve`, not generic: its tasks are compiled once, rather than once per test's handler (297
/// copies of tokio's task machinery, most of the `core` tests' build).
async fn serve_boxed(handler: Handler) -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fixture");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let seen = Arc::new(watch::Sender::new(Vec::new()));
    let handler: Arc<Mutex<Handler>> = Arc::new(Mutex::new(handler));
    let seen_for_task = Arc::clone(&seen);
    let answer: kchess_testkit::loopback::Answer = Arc::new(move |request, socket| {
        let (handler, seen) = (Arc::clone(&handler), Arc::clone(&seen_for_task));
        Box::pin(async move {
            let _ = handle(socket, request, handler, seen).await;
        })
    });
    tokio::spawn(kchess_testkit::loopback::accept(listener, answer));
    Fixture { base, seen }
}

async fn handle(
    mut socket: TcpStream,
    request: Request,
    handler: Arc<Mutex<Handler>>,
    seen: Arc<watch::Sender<Vec<Request>>>,
) -> std::io::Result<()> {
    // Recorded once the handler has run, still under its lock: a test that waited for a request
    // sees what its handler did (a stream's sender stored) and the requests in handled order.
    // Recorded before, a test on a multi-thread runtime read the sender before it was stored
    // (`a_stalled_assistance_update_never_overrides_a_newer_one`, CI 2026-11-24).
    let mut reply = {
        let mut handler = handler.lock().unwrap();
        let reply = (handler)(&request);
        seen.send_modify(|requests| requests.push(request.clone()));
        reply
    };
    loop {
        match reply {
            Reply::Gated(mut gate, inner) => {
                while !*gate.borrow() {
                    if gate.changed().await.is_err() {
                        break;
                    }
                }
                reply = *inner;
            }
            Reply::Json(status, body) => {
                return write_sized(
                    &mut socket,
                    status,
                    &[("Content-Type", "application/json".into())],
                    body.as_bytes(),
                )
                .await;
            }
            Reply::Text(status, content_type, body) => {
                return write_sized(
                    &mut socket,
                    status,
                    &[("Content-Type", content_type.into())],
                    body.as_bytes(),
                )
                .await;
            }
            Reply::WithHeaders(status, extra, body) => {
                let extra: Vec<(&str, String)> = extra;
                return write_sized(&mut socket, status, &extra, body.as_bytes()).await;
            }
            Reply::Bytes(status, extra, body) => {
                return write_sized(&mut socket, status, &extra, &body).await;
            }
            Reply::Stream(chunks) => {
                reply = Reply::StreamText(200, "application/x-ndjson", chunks);
            }
            Reply::StreamText(status, content_type, mut chunks) => {
                let head = kchess_testkit::chunked_head(status, content_type);
                socket.write_all(head.as_bytes()).await?;
                while let Some(piece) = chunks.recv().await {
                    let frame = kchess_testkit::chunk(&piece);
                    if socket.write_all(frame.as_bytes()).await.is_err() {
                        return Ok(());
                    }
                }
                socket
                    .write_all(kchess_testkit::chunk("").as_bytes())
                    .await?;
                close_after_client(&mut socket).await;
                return Ok(());
            }
            Reply::Hang => {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                return Ok(());
            }
        }
    }
}

async fn write_sized(
    socket: &mut TcpStream,
    status: u16,
    extra: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let extra: Vec<(&str, &str)> = extra
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let head = kchess_testkit::sized_head(status, &extra, body.len());
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body).await?;
    close_after_client(socket).await;
    Ok(())
}
