#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use kchess_contracts::types::{GamePageQuery, GamePageQueryFields};
use std::time::{Duration, Instant};

use kchess_contracts::CoreError;
use kchess_core::Config;
use kchess_core_base::test_host::QUIET;
use kchess_core_store::store::{self, StoreCache, StoreContext, games, library};
use kchess_domain::library::MAX_ARCHIVED_GAMES;
use kchess_testkit::random::Rng;
use rusqlite::{Connection, params};
use serde_json::json;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Position};

fn random_game(rng: &mut Rng, plies: usize) -> Vec<String> {
    let mut pos = Chess::default();
    let mut moves = Vec::new();
    for _ in 0..plies {
        let legal = pos.legal_moves();
        if legal.is_empty() {
            break;
        }
        let m = legal[(rng.next_u64() % legal.len() as u64) as usize];
        moves.push(UciMove::from_move(m, CastlingMode::Standard).to_string());
        pos.play_unchecked(m);
    }
    moves
}

fn run<T>(
    db: &Connection,
    cache: &StoreCache,
    work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
) -> T {
    let config = Config::new(std::path::PathBuf::new());
    let ctx = StoreContext {
        db,
        host: &QUIET,
        config: &config,
        cache,
    };
    work(&ctx).unwrap_or_else(|cause| panic!("{cause:?}"))
}

fn median(runs: usize, mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let started = Instant::now();
            f();
            started.elapsed()
        })
        .collect();
    times.sort();
    times[runs / 2]
}

fn ms(duration: Duration) -> String {
    format!("{:.2} ms", duration.as_secs_f64() * 1000.)
}

fn full_library(db: &Connection, cache: &StoreCache, games: usize, studies: usize) {
    let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
    for n in 0..games {
        let game = json!({
            "id": format!("game-{n}"), "source": "computer", "startedAt": n, "updatedAt": n,
            "white": "You", "black": "Stockfish", "result": "*", "reason": "Unfinished",
            "timeControl": "-", "finished": false,
            "setup": { "variant": "standard", "fen": shakmaty::fen::Fen::from_position(&Chess::default(), shakmaty::EnPassantMode::Legal).to_string() },
            "moves": random_game(&mut rng, 80),
        });
        run(db, cache, |c| {
            library::write_game(
                c.db,
                &kchess_domain::library::decode_archived_game(&game).expect("a played game"),
            )
        });
    }
    for n in 0..studies {
        let moves = random_game(&mut rng, 60);
        let mut pos = Chess::default();
        let mut pgn = String::new();
        for (ply, uci) in moves.iter().enumerate() {
            let m = uci
                .parse::<UciMove>()
                .expect("uci")
                .to_move(&pos)
                .expect("legal");
            if ply % 2 == 0 {
                pgn.push_str(&format!("{}. ", ply / 2 + 1));
            }
            pgn.push_str(&format!("{} ", shakmaty::san::San::from_move(&pos, m)));
            pos.play_unchecked(m);
        }
        pgn.push('*');
        let command = kchess_contracts::types::StudyCommandFields::Save {
            name: format!("Study {n}"),
            pgn,
            id: None,
            chapter_id: None,
        };
        run(db, cache, |c| {
            library::run_study_command(c.db, command, n as f64, false, None)
        });
    }
}

#[test]
#[ignore = "a benchmark: run with --release, --ignored and --nocapture"]
fn library_read_over_a_full_profile() {
    for (label, games, studies) in [
        ("full", MAX_ARCHIVED_GAMES, 50),
        ("games only", MAX_ARCHIVED_GAMES, 0),
        ("studies only", 0, 50),
    ] {
        let dir = tempfile::tempdir().expect("dir");
        let db = store::open(&dir.path().join("kchess.db"), &QUIET).expect("open");
        let cache = StoreCache::default();
        full_library(&db, &cache, games, studies);
        let library = run(&db, &cache, |c| library::cached_library(c, 0.0));
        assert_eq!(library.games.len(), games);
        let bytes = serde_json::to_string(&library).expect("json").len();
        let first_read = median(15, || {
            run(&db, &StoreCache::default(), |c| {
                library::cached_library(c, 0.0)
            });
        });
        let cached_read_as_json = median(15, || {
            let value = run(&db, &cache, |c| library::cached_library(c, 0.0));
            std::hint::black_box(serde_json::to_string(&value).expect("json"));
        });
        println!(
            "library, {label} ({} KiB): first read {}, read again (and as JSON) {}",
            bytes / 1024,
            ms(first_read),
            ms(cached_read_as_json)
        );
    }
}

#[test]
#[ignore = "a benchmark: run with --release, --ignored and --nocapture"]
fn game_pages_from_newest_to_oldest() {
    let dir = tempfile::tempdir().expect("dir");
    let db = store::open(&dir.path().join("kchess.db"), &QUIET).expect("open");
    let cache = StoreCache::default();
    let total = 50_000;
    let mut rng = Rng::new(7);
    let moves = random_game(&mut rng, 80).join(" ");
    db.execute_batch("BEGIN").expect("begin");
    for n in 0..total {
        db.execute(
            "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status,
                                winner, color, opponent, opponentRating, playerRating, moves)
             VALUES ('Alice', ?1, ?2, ?2, 1, 'blitz', 'blitz', 'mate', ?3, 'white', ?4, 1500, 1500, ?5)",
            params![
                format!("g{n:06}"),
                1_600_000_000_000_i64 + n * 60_000,
                if n % 3 == 0 { "white" } else { "black" },
                format!("Opponent{}", n % 400),
                moves
            ],
        )
        .expect("insert");
    }
    db.execute_batch("COMMIT").expect("commit");
    let size = 50;
    for (label, account) in [("every account", None), ("one account", Some("alice"))] {
        let mut figures = Vec::new();
        for page in [0, 100, 500, 999] {
            let query = GamePageQuery::new(GamePageQueryFields {
                account: account.map(str::to_string),
                offset: (page * size) as u64,
                limit: size as u64,
                ..GamePageQueryFields::default()
            })
            .expect("a page the core takes");
            let time = median(15, || {
                let answer = run(&db, &cache, |c| games::game_page(c, &query));
                assert_eq!(answer.games.len(), size);
            });
            figures.push(format!("page {page}: {}", ms(time)));
        }
        println!("gamePage, {label}, {total} games: {}", figures.join(", "));
    }
}

#[test]
#[ignore = "a benchmark: run with --release, --ignored and --nocapture"]
fn a_moves_save_into_a_full_game_history() {
    let dir = tempfile::tempdir().expect("dir");
    let db = store::open(&dir.path().join("kchess.db"), &QUIET).expect("open");
    let cache = StoreCache::default();
    full_library(&db, &cache, 499, 0);
    let mut rng = Rng::new(7);
    let moves = random_game(&mut rng, 80);
    let fen = shakmaty::fen::Fen::from_position(&Chess::default(), shakmaty::EnPassantMode::Legal)
        .to_string();
    let mut ply = 0;
    let save = median(41, || {
        ply = ply % moves.len() + 1;
        let game = json!({
            "id": "playing", "source": "computer", "startedAt": 0, "updatedAt": ply,
            "white": "You", "black": "Stockfish", "result": "*", "reason": "Unfinished",
            "timeControl": "-", "finished": false, "setup": { "variant": "standard", "fen": fen },
            "moves": moves[..ply],
        });
        let game = kchess_domain::library::decode_archived_game(&game).expect("a played game");
        run(&db, &cache, |c| library::write_game(c.db, &game));
    });
    println!("a move's save beside 499 played games: {}", ms(save));
}
