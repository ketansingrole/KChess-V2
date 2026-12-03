//! Lichess in memory, for a simulation: the core's transport (`kchess_core::net::Transport`)
//! answers each request from one game's state instead of the network, on tokio's clock, so a
//! test runs the real core against it on the paused clock in milliseconds and every run of a seed
//! is the same run.
//!
//! The seed decides the faults: how long each answer and each of the opponent's moves takes,
//! which lines arrive split across chunks, which streams drop or fall silent and when, and what
//! becomes of each move: played, played with its answer lost or answered 502 (the ambiguous
//! answers a move must never be retried on), or refused for too many requests. Every request is
//! kept, with when it came, so a test checks what the core sent as well as what it reported.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream;
use kchess_core::net::{Answer, NetError, Transport, answer};
use kchess_testkit::random::Rng;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

/// Where the simulated Lichess is; nothing listens there.
pub const ORIGIN: &str = "http://lichess.test";
/// The game in progress.
pub const GAME: &str = "Sim12345";
/// How often an open stream sends a keep-alive blank line, as Lichess does.
const HEARTBEAT: Duration = Duration::from_secs(6);

type Chunk = Result<Bytes, std::io::Error>;

/// What goes wrong, and how often: chances are in a hundred.
#[derive(Clone, Debug)]
pub struct Faults {
    /// The longest an answer takes to start.
    pub latency: Duration,
    /// The longest the opponent takes to reply.
    pub think: Duration,
    /// A line arrives in two chunks.
    pub split_line: u32,
    /// A stream drops after one of its lines.
    pub drop_stream: u32,
    /// A stream falls silent after one of its lines, keep-alives too, and stays open.
    pub stall_stream: u32,
    /// A move is played but its answer never arrives.
    pub lose_answer: u32,
    /// A move is played but answered 502.
    pub fail_answer: u32,
    /// A move is refused for too many requests, unplayed.
    pub throttle: u32,
    /// A read other than a stream answers 503.
    pub unavailable: u32,
}

impl Faults {
    /// Faults drawn from `rng`: some seeds run on a calm network, others on a bad one.
    pub fn drawn(rng: &mut Rng) -> Faults {
        Faults {
            latency: Duration::from_millis(rng.below(1_500) as u64),
            think: Duration::from_millis(rng.below(4_000) as u64),
            split_line: rng.below(50) as u32,
            drop_stream: rng.below(30) as u32,
            stall_stream: rng.below(10) as u32,
            lose_answer: rng.below(30) as u32,
            fail_answer: rng.below(15) as u32,
            throttle: rng.below(15) as u32,
            unavailable: rng.below(20) as u32,
        }
    }
}

/// One request as Lichess received it.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub at: Instant,
    /// Its answer's status; 0 when it got none.
    pub status: u16,
}

/// What became of a move Lichess received.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoveFate {
    Played,
    /// Played, and its answer lost.
    PlayedUnanswered,
    /// Played, and answered 502.
    PlayedFailed,
    /// Refused for too many requests, unplayed.
    Throttled,
    /// Refused: not that move's turn, or the game is over.
    Refused,
}

impl MoveFate {
    pub fn played(self) -> bool {
        matches!(
            self,
            MoveFate::Played | MoveFate::PlayedUnanswered | MoveFate::PlayedFailed
        )
    }
}

/// An open stream: Lichess writes its lines, and a keep-alive while it is not silent.
struct Open {
    sender: UnboundedSender<Chunk>,
    silent: Arc<AtomicBool>,
}

impl Open {
    fn new() -> (Open, UnboundedReceiver<Chunk>) {
        let (sender, receiver) = unbounded_channel();
        let silent = Arc::new(AtomicBool::new(false));
        let (beating, quiet) = (sender.downgrade(), Arc::clone(&silent));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(HEARTBEAT).await;
                let Some(sender) = beating.upgrade() else {
                    return;
                };
                if quiet.load(Ordering::SeqCst) {
                    continue;
                }
                if sender.send(Ok(Bytes::from_static(b"\n"))).is_err() {
                    return;
                }
            }
        });
        (Open { sender, silent }, receiver)
    }
}

/// What a stream does after a line.
enum Next {
    Stays,
    Drops,
    FallsSilent,
}

struct World {
    rng: Rng,
    faults: Faults,
    /// The game's moves, white's first: Alice plays white, the opponent black.
    script: Vec<&'static str>,
    played: usize,
    over: bool,
    game_streams: Vec<Open>,
    event_streams: Vec<Open>,
    /// Streams fallen silent, held open: their readers have to notice.
    silent: Vec<Open>,
    seen: Vec<Seen>,
    moves: Vec<(String, usize, MoveFate)>,
    unknown: BTreeMap<String, usize>,
}

/// Lichess, as far as one game of Alice's goes.
#[derive(Clone)]
pub struct SimLichess {
    world: Arc<Mutex<World>>,
}

impl SimLichess {
    /// Alice's game in progress, white to move, its moves `script`; the run's faults and choices
    /// come from `seed`.
    pub fn new(seed: u64, script: Vec<&'static str>) -> SimLichess {
        let mut rng = Rng::new(seed);
        let faults = Faults::drawn(&mut rng);
        SimLichess {
            world: Arc::new(Mutex::new(World {
                rng,
                faults,
                script,
                played: 0,
                over: false,
                game_streams: Vec::new(),
                event_streams: Vec::new(),
                silent: Vec::new(),
                seen: Vec::new(),
                moves: Vec::new(),
                unknown: BTreeMap::new(),
            })),
        }
    }

    pub fn faults(&self) -> Faults {
        self.world().faults.clone()
    }

    /// The moves Lichess has played.
    pub fn played(&self) -> Vec<String> {
        let world = self.world();
        world.script[..world.played]
            .iter()
            .map(|uci| uci.to_string())
            .collect()
    }

    pub fn over(&self) -> bool {
        self.world().over
    }

    /// Every request so far, in order.
    pub fn seen(&self) -> Vec<Seen> {
        self.world().seen.clone()
    }

    /// Every move Lichess received: its move, the ply it came at and what became of it.
    pub fn moves(&self) -> Vec<(String, usize, MoveFate)> {
        self.world().moves.clone()
    }

    /// The paths Lichess had no answer for, with how often each was asked.
    pub fn unknown(&self) -> BTreeMap<String, usize> {
        self.world().unknown.clone()
    }

    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    /// The opponent's reply to the move at `ply`, after it thinks.
    fn reply_later(&self, ply: usize) {
        let think = {
            let mut world = self.world();
            let most = world.faults.think.as_millis() as usize;
            Duration::from_millis(world.rng.below(most + 1) as u64)
        };
        let this = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(think).await;
            let mut world = this.world();
            if world.over || world.played != ply + 1 {
                return;
            }
            world.played += 1;
            world.advance();
        });
    }
}

impl World {
    fn state(&self) -> Value {
        let moves = self.script[..self.played].join(" ");
        if self.over {
            json!({ "type": "gameState", "moves": moves, "wtime": 600000, "btime": 600000,
                    "winc": 0, "binc": 0, "status": "mate", "winner": "white" })
        } else {
            json!({ "type": "gameState", "moves": moves, "wtime": 600000, "btime": 600000,
                    "winc": 0, "binc": 0, "status": "started" })
        }
    }

    fn full(&self) -> Value {
        json!({
            "type": "gameFull",
            "id": GAME,
            "rated": false,
            "variant": { "key": "standard", "name": "Standard" },
            "speed": "rapid",
            "clock": { "initial": 600000, "increment": 0 },
            "white": { "id": "alice", "name": "Alice", "rating": 1500 },
            "black": { "id": "bob", "name": "Bob", "rating": 1500 },
            "initialFen": "startpos",
            "state": self.state(),
        })
    }

    fn game_ref(&self) -> Value {
        let mut game = json!({ "gameId": GAME, "id": GAME, "speed": "rapid", "color": "white",
                               "compat": { "board": true, "bot": false } });
        if self.over {
            game["status"] = json!({ "id": 30, "name": "mate" });
            game["winner"] = json!("white");
        }
        game
    }

    /// The game moved on: every game stream hears its new state, and once the script is played
    /// the game is over, its streams close and the event stream hears it finished.
    fn advance(&mut self) {
        if self.played == self.script.len() {
            self.over = true;
        }
        let line = self.state();
        let streams = std::mem::take(&mut self.game_streams);
        self.game_streams = self.write(streams, &line);
        if self.over {
            self.game_streams.clear();
            let finish = json!({ "type": "gameFinish", "game": self.game_ref() });
            let streams = std::mem::take(&mut self.event_streams);
            self.event_streams = self.write(streams, &finish);
        }
    }

    /// Writes `line` to each of `streams`, and keeps those still open.
    fn write(&mut self, streams: Vec<Open>, line: &Value) -> Vec<Open> {
        let mut kept = Vec::new();
        for stream in streams {
            if !self.send(&stream, line) {
                continue;
            }
            match self.next() {
                Next::Stays => kept.push(stream),
                Next::Drops => {
                    let _ = stream.sender.send(Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "simulated drop",
                    )));
                }
                Next::FallsSilent => {
                    stream.silent.store(true, Ordering::SeqCst);
                    self.silent.push(stream);
                }
            }
        }
        kept
    }

    fn next(&mut self) -> Next {
        let (drop, stall) = (self.faults.drop_stream, self.faults.stall_stream);
        if self.rng.chance(drop) {
            Next::Drops
        } else if self.rng.chance(stall) {
            Next::FallsSilent
        } else {
            Next::Stays
        }
    }

    /// Sends `line` down `stream`, in one chunk or two; false when nobody reads it any more.
    fn send(&mut self, stream: &Open, line: &Value) -> bool {
        let text = Bytes::from(format!("{line}\n"));
        let percent = self.faults.split_line;
        if self.rng.chance(percent) {
            let at = 1 + self.rng.below(text.len() - 1);
            let (head, tail) = (text.slice(..at), text.slice(at..));
            return stream.sender.send(Ok(head)).is_ok() && stream.sender.send(Ok(tail)).is_ok();
        }
        stream.sender.send(Ok(text)).is_ok()
    }

    fn playing(&self) -> Value {
        let now_playing = if self.over {
            json!([])
        } else {
            json!([{ "gameId": GAME, "fullId": GAME, "color": "white", "fen": "",
                     "isMyTurn": self.played.is_multiple_of(2), "speed": "rapid", "perf": "rapid",
                     "rated": false, "variant": { "key": "standard" },
                     "opponent": { "id": "bob", "username": "Bob" } }])
        };
        json!({ "nowPlaying": now_playing })
    }

    /// A move of Alice's arrived at this ply.
    fn receive_move(&mut self, uci: &str) -> (usize, MoveFate) {
        let ply = self.played;
        let expected = self.script.get(ply).copied();
        let percent = self.faults.throttle;
        let fate = if self.rng.chance(percent) {
            MoveFate::Throttled
        } else if self.over || ply % 2 == 1 || expected != Some(uci) {
            MoveFate::Refused
        } else {
            self.played += 1;
            self.advance();
            let (lose, fail) = (self.faults.lose_answer, self.faults.fail_answer);
            if self.rng.chance(lose) {
                MoveFate::PlayedUnanswered
            } else if self.rng.chance(fail) {
                MoveFate::PlayedFailed
            } else {
                MoveFate::Played
            }
        };
        self.moves.push((uci.to_string(), ply, fate));
        (ply, fate)
    }
}

fn body(receiver: UnboundedReceiver<Chunk>) -> impl futures_util::Stream<Item = Chunk> {
    stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|chunk| (chunk, receiver))
    })
}

fn json_answer(url: reqwest::Url, status: u16, value: Value) -> reqwest::Response {
    let text = Bytes::from(value.to_string());
    answer(
        url,
        status,
        &[("content-type", "application/json")],
        stream::iter([Ok(text)]),
    )
    .unwrap()
}

fn ndjson_answer(url: reqwest::Url, receiver: UnboundedReceiver<Chunk>) -> reqwest::Response {
    answer(
        url,
        200,
        &[("content-type", "application/x-ndjson")],
        body(receiver),
    )
    .unwrap()
}

impl Transport for SimLichess {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let this = self.clone();
        Box::pin(async move {
            let url = request.url().clone();
            let method = request.method().as_str().to_string();
            let path = url.path().to_string();
            let latency = {
                let mut world = this.world();
                world.seen.push(Seen {
                    method: method.clone(),
                    path: path.clone(),
                    at: Instant::now(),
                    status: 0,
                });
                let most = world.faults.latency.as_millis() as usize;
                (
                    world.seen.len() - 1,
                    Duration::from_millis(world.rng.below(most + 1) as u64),
                )
            };
            let (index, latency) = latency;
            tokio::time::sleep(latency).await;
            let answered = this.answer(url, &method, &path);
            if let Ok(response) = &answered {
                this.world().seen[index].status = response.status().as_u16();
            }
            answered
        })
    }
}

impl SimLichess {
    fn answer(
        &self,
        url: reqwest::Url,
        method: &str,
        path: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.world();
        let game_stream = format!("/api/board/game/stream/{GAME}");
        let move_prefix = format!("/api/board/game/{GAME}/move/");
        if method == "GET" && path == game_stream {
            // A finished game's stream sends the game in full and closes.
            let (stream, receiver) = Open::new();
            let full = world.full();
            let streams = world.write(vec![stream], &full);
            if !world.over {
                world.game_streams.extend(streams);
            }
            return Ok(ndjson_answer(url, receiver));
        }
        if method == "GET" && path == "/api/stream/event" {
            // Lichess replays the games in progress on every connect.
            let (stream, receiver) = Open::new();
            let streams = if world.over {
                vec![stream]
            } else {
                let start = json!({ "type": "gameStart", "game": world.game_ref() });
                world.write(vec![stream], &start)
            };
            world.event_streams.extend(streams);
            return Ok(ndjson_answer(url, receiver));
        }
        if method == "POST"
            && let Some(uci) = path.strip_prefix(&move_prefix)
        {
            let (ply, fate) = world.receive_move(uci);
            let over = world.over;
            drop(world);
            if fate.played() && !over {
                self.reply_later(ply);
            }
            return match fate {
                MoveFate::Played => Ok(json_answer(url, 200, json!({ "ok": true }))),
                MoveFate::PlayedUnanswered => Err(NetError::Transport {
                    timeout: false,
                    message: "simulated: the connection reset before the answer".into(),
                }),
                MoveFate::PlayedFailed => {
                    Ok(json_answer(url, 502, json!({ "error": "Bad gateway" })))
                }
                MoveFate::Throttled => Ok(json_answer(
                    url,
                    429,
                    json!({ "error": "Too many requests. Try again later." }),
                )),
                MoveFate::Refused => Ok(json_answer(
                    url,
                    400,
                    json!({ "error": "Not your turn, or game already over" }),
                )),
            };
        }
        let percent = world.faults.unavailable;
        if method == "GET" && world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        match (method, path) {
            ("GET", "/api/account/playing") => Ok(json_answer(url, 200, world.playing())),
            ("GET", "/api/account") => Ok(json_answer(
                url,
                200,
                json!({ "id": "alice", "username": "Alice" }),
            )),
            ("GET", "/api/challenge") => Ok(json_answer(url, 200, json!({ "in": [], "out": [] }))),
            ("GET", "/api/users/status") => Ok(json_answer(
                url,
                200,
                json!([{ "id": "bob", "name": "Bob", "online": true }]),
            )),
            _ => {
                *world.unknown.entry(format!("{method} {path}")).or_default() += 1;
                Ok(json_answer(url, 404, json!({ "error": "Not found" })))
            }
        }
    }
}
