//! What `cargo xtask bench` plays against the stand-in: a signed-in account, a game or TV playing
//! a line by itself.

use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kchess_domain::training::openings::RUY_LOPEZ_CHIGORIN;
use serde_json::{Value, json};

use super::{Handle, Lichess, START_FEN, Session, stream};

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
pub(super) const BENCH_CODE: &str = "bench";

/// How often a scripted line moves: the benchmark's line lasts its warm-up and a 30 s run.
pub const LINE_MOVE_EVERY: Duration = Duration::from_millis(1500);

/// A stand-in of its own for one benchmark scenario, playing the benchmark's line
/// (`RUY_LOPEZ_CHIGORIN`): `Bench` signs in with the code the benchmark's login returns.
pub fn bench(script: Script) -> std::io::Result<Lichess> {
    let moves: &'static [&'static str] = &RUY_LOPEZ_CHIGORIN;
    let session = Handle(Arc::new(Mutex::new(Session {
        username: BENCH_USERNAME.to_string(),
        game: script == Script::Game,
        autoplay: (script == Script::Game).then_some(moves),
        ..Session::default()
    })));
    let lichess = Lichess::start(&[])?;
    kchess_host::lock(&lichess.stand.sessions).insert(BENCH_CODE.to_string(), session);
    *kchess_host::lock(&lichess.stand.tv_line) =
        (script == Script::Tv).then(|| line_positions(moves));
    Ok(lichess)
}

pub(super) fn line_positions(line: &[&'static str]) -> &'static [(&'static str, &'static str)] {
    let fens = kchess_domain::replay::replay_positions(START_FEN, line);
    Box::leak(
        line.iter()
            .zip(fens.into_iter().skip(1))
            .map(|(uci, position)| (*uci, &*Box::leak(position.fen.into_boxed_str())))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    )
}

/// A TV feed playing `line` from the usual start, one move every `LINE_MOVE_EVERY` from when it
/// opens.
pub(super) fn tv_line(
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
pub(super) fn line_state(line: &[&str], plies: usize, elapsed: Duration) -> Value {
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
pub(super) fn line_game_next(line: &[&str], sent: usize, since: Instant) -> Option<Value> {
    let plies = sent;
    (plies <= line.len() && since.elapsed() >= LINE_MOVE_EVERY * plies as u32)
        .then(|| line_state(line, plies, since.elapsed()))
}

/// A scripted TV game's next move on a feed opened at `since`, once its time has come (`sent`
/// lines so far, `featured` first): each side's clock loses a second a move.
pub(super) fn line_tv_next(line: &[(&str, &str)], sent: usize, since: Instant) -> Option<Value> {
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
