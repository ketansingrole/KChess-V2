#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use shakmaty::san::San;
use shakmaty::{Chess, Position};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const LICHESS_PAUSE_BETWEEN_REQUESTS: Duration = Duration::from_millis(1500);

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

#[derive(Clone, Copy)]
struct Link {
    name: &'static str,
    bytes_per_second: u64,
    round_trip: Duration,
}

const LINKS: [Link; 3] = [
    Link {
        name: "mobile 3 Mbit/s, 120 ms",
        bytes_per_second: 3_000_000 / 8,
        round_trip: Duration::from_millis(120),
    },
    Link {
        name: "home 25 Mbit/s, 40 ms",
        bytes_per_second: 25_000_000 / 8,
        round_trip: Duration::from_millis(40),
    },
    Link {
        name: "fast 200 Mbit/s, 15 ms",
        bytes_per_second: 200_000_000 / 8,
        round_trip: Duration::from_millis(15),
    },
];

#[derive(Default, Clone, Copy)]
struct Sample {
    wire_bytes: u64,
    body_bytes: u64,
    headers: Duration,
    total: Duration,
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1).cloned())
    };
    let runs: usize = value("--runs").and_then(|v| v.parse().ok()).unwrap_or(5);
    if args.first().map(String::as_str) == Some("live") {
        let user = value("--user").unwrap_or_else(|| "DrNykterstein".into());
        live(&user, runs).await;
    } else {
        local(runs).await;
    }
}

fn before_client(direct: bool) -> reqwest::Client {
    let builder = kchess_core_lichess::lichess::client::http_client_builder().no_gzip();
    if direct { builder.no_proxy() } else { builder }
        .build()
        .expect("client")
}

fn after_client(direct: bool) -> reqwest::Client {
    let builder = kchess_core_lichess::lichess::client::http_client_builder();
    if direct { builder.no_proxy() } else { builder }
        .build()
        .expect("client")
}

async fn timed(client: &reqwest::Client, url: &str) -> Sample {
    let start = Instant::now();
    let mut response = client.get(url).send().await.expect("request");
    assert!(
        response.status().is_success(),
        "{url}: {}",
        response.status()
    );
    let headers = start.elapsed();
    let mut body_bytes = 0u64;
    while let Some(chunk) = response.chunk().await.expect("body") {
        body_bytes += chunk.len() as u64;
    }
    Sample {
        wire_bytes: 0,
        body_bytes,
        headers,
        total: start.elapsed(),
    }
}

fn before_first_on_even_runs(run: usize) -> [bool; 2] {
    [run.is_multiple_of(2), !run.is_multiple_of(2)]
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

fn summarize(samples: &[Sample]) -> Sample {
    Sample {
        wire_bytes: samples[0].wire_bytes,
        body_bytes: samples[0].body_bytes,
        headers: median(samples.iter().map(|s| s.headers).collect()),
        total: median(samples.iter().map(|s| s.total).collect()),
    }
}

fn kib(bytes: u64) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}

fn ms(duration: Duration) -> String {
    format!("{:.0} ms", duration.as_secs_f64() * 1000.0)
}

fn report(name: &str, before: Sample, after: Sample) {
    let wire = 100.0 * (after.wire_bytes as f64 / before.wire_bytes.max(1) as f64 - 1.0);
    let time = 100.0 * (after.total.as_secs_f64() / before.total.as_secs_f64() - 1.0);
    println!(
        "| {name} | {} → {} ({wire:+.0}%) | {} → {} | {} → {} ({time:+.0}%) |",
        kib(before.wire_bytes),
        kib(after.wire_bytes),
        ms(before.headers),
        ms(after.headers),
        ms(before.total),
        ms(after.total),
    );
}

fn table_head() {
    println!("| Request | On the wire | Headers | Whole body |");
    println!("| --- | --- | --- | --- |");
}

struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn export_ndjson_line(random: &mut Xorshift, index: u64) -> String {
    let mut position = Chess::default();
    let mut sans = Vec::new();
    let plies = 40 + random.below(80);
    for _ in 0..plies {
        let moves = position.legal_moves();
        if moves.is_empty() {
            break;
        }
        let chosen = moves[random.below(moves.len() as u64) as usize];
        sans.push(San::from_move(&position, chosen).to_string());
        position.play_unchecked(chosen);
    }
    let mut clocks = Vec::new();
    let (mut white, mut black) = (18_003i64, 18_003i64);
    for ply in 0..sans.len() {
        let spent = random.below(600) as i64;
        let clock = if ply % 2 == 0 { &mut white } else { &mut black };
        *clock = (*clock - spent + 200).max(10);
        clocks.push(*clock);
    }
    let analysed = random.below(4) == 0;
    let evals: Vec<String> = sans
        .iter()
        .map(|_| format!("{{\"eval\":{}}}", random.below(400) as i64 - 200))
        .collect();
    let id = format!("g{index:07}");
    let (white_name, black_name) = ("Alice", format!("Opponent{}", random.below(500)));
    let (white_rating, black_rating) = (1500 + random.below(400), 1500 + random.below(400));
    let created = 1_760_000_000_000u64 + index * 600_000;
    let mut pgn = format!(
        "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/{id}\"]\n[Date \"2026.10.{:02}\"]\n[White \"{white_name}\"]\n[Black \"{black_name}\"]\n[Result \"1-0\"]\n[GameId \"{id}\"]\n[UTCDate \"2026.10.{:02}\"]\n[UTCTime \"12:{:02}:00\"]\n[WhiteElo \"{white_rating}\"]\n[BlackElo \"{black_rating}\"]\n[WhiteRatingDiff \"+6\"]\n[BlackRatingDiff \"-6\"]\n[Variant \"Standard\"]\n[TimeControl \"180+2\"]\n[ECO \"C20\"]\n[Opening \"King's Pawn Game\"]\n[Termination \"Normal\"]\n\n",
        1 + index % 28,
        1 + index % 28,
        index % 60
    );
    for (ply, san) in sans.iter().enumerate() {
        if ply % 2 == 0 {
            pgn.push_str(&format!("{}. ", ply / 2 + 1));
        }
        let centis = clocks[ply];
        pgn.push_str(&format!(
            "{san} {{ [%clk 0:{:02}:{:02}] }} ",
            centis / 6000,
            centis / 100 % 60
        ));
    }
    pgn.push_str("1-0\n\n\n");
    let analysis = if analysed {
        format!(
            ",\"analysis\":[{}],\"players\":{{\"white\":{{\"user\":{{\"name\":\"{white_name}\",\"id\":\"alice\"}},\"rating\":{white_rating},\"ratingDiff\":6,\"analysis\":{{\"inaccuracy\":2,\"mistake\":1,\"blunder\":0,\"acpl\":31,\"accuracy\":88}}}},\"black\":{{\"user\":{{\"name\":\"{black_name}\",\"id\":\"{}\"}},\"rating\":{black_rating},\"ratingDiff\":-6,\"analysis\":{{\"inaccuracy\":3,\"mistake\":2,\"blunder\":1,\"acpl\":54,\"accuracy\":76}}}}}}",
            evals.join(","),
            black_name.to_lowercase()
        )
    } else {
        format!(
            ",\"players\":{{\"white\":{{\"user\":{{\"name\":\"{white_name}\",\"id\":\"alice\"}},\"rating\":{white_rating},\"ratingDiff\":6}},\"black\":{{\"user\":{{\"name\":\"{black_name}\",\"id\":\"{}\"}},\"rating\":{black_rating},\"ratingDiff\":-6}}}}",
            black_name.to_lowercase()
        )
    };
    let clocks: Vec<String> = clocks.iter().map(i64::to_string).collect();
    format!(
        "{{\"id\":\"{id}\",\"rated\":true,\"variant\":\"standard\",\"speed\":\"blitz\",\"perf\":\"blitz\",\"createdAt\":{created},\"lastMoveAt\":{},\"status\":\"resign\",\"source\":\"pool\"{analysis},\"winner\":\"white\",\"opening\":{{\"eco\":\"C20\",\"name\":\"King's Pawn Game\",\"ply\":1}},\"moves\":\"{}\",\"clocks\":[{}],\"pgn\":{},\"clock\":{{\"initial\":180,\"increment\":2,\"totalTime\":260}}}}\n",
        created + 400_000,
        sans.join(" "),
        clocks.join(","),
        serde_json::to_string(&pgn).unwrap()
    )
}

const NDJSON: &str = "application/x-ndjson";
const JSON: &str = "application/json";

struct Payload {
    name: &'static str,
    body: String,
    content_type: &'static str,
    path: &'static str,
}

fn payloads() -> Vec<Payload> {
    let mut random = Xorshift(0x5eed_cafe);
    let export: String = (0..300)
        .map(|i| export_ndjson_line(&mut random, i))
        .collect();
    let small_export: String = (0..20)
        .map(|i| export_ndjson_line(&mut random, 1000 + i))
        .collect();
    let perfs: serde_json::Map<String, serde_json::Value> = [
        "bullet",
        "blitz",
        "rapid",
        "classical",
        "correspondence",
        "chess960",
        "kingOfTheHill",
        "threeCheck",
        "antichess",
        "atomic",
        "horde",
        "racingKings",
        "crazyhouse",
        "puzzle",
        "storm",
        "racer",
        "streak",
    ]
    .iter()
    .map(|perf| {
        let stats =
            serde_json::json!({"games": 812, "rating": 1834, "rd": 45, "prog": 12, "prov": false});
        (perf.to_string(), stats)
    })
    .collect();
    let profile = serde_json::json!({
        "id": "alice", "username": "Alice", "createdAt": 1_600_000_000_000u64,
        "seenAt": 1_760_000_000_000u64, "playTime": {"total": 3_200_000, "tv": 0},
        "url": "https://lichess.org/@/Alice",
        "count": {"all": 9120, "rated": 8700, "ai": 12, "draw": 400, "loss": 4100, "win": 4620},
        "perfs": perfs,
        "profile": {"flag": "NL", "bio": "Chess player.", "fideRating": 1800, "links": "https://example.org"},
    })
    .to_string();
    let cloud = serde_json::json!({
        "fen": START_FEN, "knodes": 85_000_000, "depth": 52,
        "pvs": [
            {"moves": "e7e5 g1f3 b8c6 f1b5 g8f6 e1g1 f6e4 f1e1 e4d6 f3e5 f8e7 b5f1 c6e5 e1e5 e8g8 d2d4", "cp": 26},
            {"moves": "c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6 c1e3 e7e5 d4b3 c8e6 f2f3 f8e7 d1d2", "cp": 31},
            {"moves": "e7e6 d2d4 d7d5 b1c3 g8f6 c1g5 f8e7 e4e5 f6d7 g5e7 d8e7 f2f4 a7a6 g1f3 c7c5 d4c5", "cp": 34},
        ]
    })
    .to_string();
    vec![
        Payload {
            name: "Game sync, 300 games",
            body: export,
            content_type: NDJSON,
            path: "/api/games/user/Alice",
        },
        Payload {
            name: "Game sync, 20 games",
            body: small_export,
            content_type: NDJSON,
            path: "/api/games/user/Bob",
        },
        Payload {
            name: "Profile",
            body: profile,
            content_type: JSON,
            path: "/api/user/Alice",
        },
        Payload {
            name: "Cloud evaluation",
            body: cloud,
            content_type: JSON,
            path: "/api/cloud-eval",
        },
    ]
}

fn gzip(body: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(1));
    encoder.write_all(body).unwrap();
    encoder.finish().unwrap()
}

async fn stand_in(
    link: Link,
    routes: Arc<Vec<(String, &'static str, String)>>,
    wire: Arc<AtomicU64>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let routes = Arc::clone(&routes);
            let wire = Arc::clone(&wire);
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut buffer = [0u8; 2048];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    let Ok(read) = socket.read(&mut buffer).await else {
                        return;
                    };
                    if read == 0 {
                        return;
                    }
                    head.extend_from_slice(&buffer[..read]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                let head = head.to_lowercase();
                let path = path.split('?').next().unwrap_or("").to_string();
                let accepts_gzip = head
                    .lines()
                    .any(|line| line.starts_with("accept-encoding:") && line.contains("gzip"));
                let Some((_, kind, body)) = routes.iter().find(|(p, _, _)| *p == path) else {
                    return;
                };
                let (body, encoding) = if accepts_gzip {
                    (gzip(body.as_bytes()), "Content-Encoding: gzip\r\n")
                } else {
                    (body.as_bytes().to_vec(), "")
                };
                tokio::time::sleep(link.round_trip).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\n{encoding}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                if socket.write_all(header.as_bytes()).await.is_err() {
                    return;
                }
                let tick = Duration::from_millis(5);
                let slice = (link.bytes_per_second / 200).max(1) as usize;
                let started = Instant::now();
                for (at, piece) in body.chunks(slice).enumerate() {
                    if socket.write_all(piece).await.is_err() {
                        return;
                    }
                    wire.fetch_add(piece.len() as u64, Ordering::Relaxed);
                    let due = started + tick * (at as u32 + 1);
                    tokio::time::sleep_until(due.into()).await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });
    base
}

async fn local(runs: usize) {
    let payloads = payloads();
    let routes: Arc<Vec<(String, &'static str, String)>> = Arc::new(
        payloads
            .iter()
            .map(|payload| {
                (
                    payload.path.to_string(),
                    payload.content_type,
                    payload.body.clone(),
                )
            })
            .collect(),
    );
    println!("Local stand-in, gzip level 1, median of {runs} runs.\n");
    for link in LINKS {
        println!("### {}\n", link.name);
        table_head();
        let wire = Arc::new(AtomicU64::new(0));
        let base = stand_in(link, Arc::clone(&routes), Arc::clone(&wire)).await;
        let (before_http, after_http) = (before_client(true), after_client(true));
        for payload in &payloads {
            let url = format!("{base}{}", payload.path);
            let (mut before, mut after) = (Vec::new(), Vec::new());
            for run in 0..runs {
                for is_before in before_first_on_even_runs(run) {
                    let client = if is_before { &before_http } else { &after_http };
                    wire.store(0, Ordering::Relaxed);
                    let mut sample = timed(client, &url).await;
                    sample.wire_bytes = wire.load(Ordering::Relaxed);
                    if is_before { &mut before } else { &mut after }.push(sample);
                }
            }
            let (before, after) = (summarize(&before), summarize(&after));
            assert_eq!(before.body_bytes, after.body_bytes, "decoded bodies differ");
            report(payload.name, before, after);
        }
        println!();
    }
}

async fn wire_size(url: &str, gzip: bool) -> (u64, Option<String>) {
    let client = before_client(false);
    let mut request = client.get(url);
    if gzip {
        request = request.header(reqwest::header::ACCEPT_ENCODING, "gzip");
    }
    let mut response = request.send().await.expect("request");
    let encoding = response
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut bytes = 0;
    while let Some(chunk) = response.chunk().await.expect("body") {
        bytes += chunk.len() as u64;
    }
    (bytes, encoding)
}

async fn live(user: &str, runs: usize) {
    let flags = "moves=true&pgnInJson=true&clocks=true&evals=true&accuracy=true&opening=true";
    let fen = START_FEN.replace(' ', "%20");
    let requests = [
        (
            "Game sync, 100 games",
            format!("https://lichess.org/api/games/user/{user}?max=100&{flags}"),
        ),
        (
            "Game sync, 20 games",
            format!("https://lichess.org/api/games/user/{user}?max=20&{flags}"),
        ),
        ("Profile", format!("https://lichess.org/api/user/{user}")),
        (
            "Cloud evaluation",
            format!("https://lichess.org/api/cloud-eval?fen={fen}&multiPv=3"),
        ),
    ];
    println!("lichess.org, median of {runs} runs.\n");
    table_head();
    let (before_http, after_http) = (before_client(false), after_client(false));
    for (name, url) in &requests {
        let (plain, _) = wire_size(url, false).await;
        let (packed, encoding) = wire_size(url, true).await;
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for run in 0..runs {
            for is_before in before_first_on_even_runs(run) {
                let client = if is_before { &before_http } else { &after_http };
                let sample = timed(client, url).await;
                if is_before { &mut before } else { &mut after }.push(sample);
                tokio::time::sleep(LICHESS_PAUSE_BETWEEN_REQUESTS).await;
            }
        }
        let mut before = summarize(&before);
        let mut after = summarize(&after);
        before.wire_bytes = plain;
        after.wire_bytes = packed;
        report(name, before, after);
        if encoding.as_deref() != Some("gzip") {
            println!("|   ↳ Lichess sent this one uncompressed | | | |");
        }
    }
}
