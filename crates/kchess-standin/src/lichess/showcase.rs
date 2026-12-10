//! The showcase account: years of ratings and games, for screenshots of the pages that show them,
//! and the games a test sets up from a position.

use serde_json::{Value, json};

use super::now_ms;

/// A showcase account: rated in every speed, Blitz climbing.
pub(super) fn showcase_account(username: &str) -> Value {
    let perf = |games: u32, rating: u32, prog: i32| json!({ "games": games, "rating": rating, "rd": 55, "prog": prog });
    json!({
        "id": username.to_lowercase(),
        "username": username,
        "createdAt": 1_600_000_000_000u64,
        "seenAt": now_ms(),
        "perfs": {
            "bullet": perf(412, 1302, -6),
            "blitz": perf(2870, 1445, 41),
            "rapid": perf(560, 1538, 12),
            "classical": perf(55, 1610, 0),
            "puzzle": perf(1240, 1820, 18),
        },
        "count": { "all": 3897, "rated": 3810, "win": 2014, "loss": 1779, "draw": 104 },
        "playTime": { "total": 4_200_000, "tv": 0 }
    })
}

/// A pseudo-random walk, the same every run: two years of a rating, ending at `end`.
fn walk(seed: u64, points: usize, end: i64, spread: i64) -> Vec<i64> {
    let mut state = seed;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((state >> 33) % 1000) as i64
    };
    let mut ratings = vec![end];
    for _ in 1..points {
        let last = *ratings.last().unwrap_or(&end);
        ratings.push(last - (next() * spread / 1000 - spread / 2) - 1);
    }
    ratings.reverse();
    ratings
}

/// Lichess's rating history: one series per speed, a point a few days apart.
pub(super) fn showcase_history() -> Value {
    let today = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date();
    let series = |name: &str, seed: u64, points: usize, end: i64, every: i64| {
        let ratings = walk(seed, points, end, 34);
        let points: Vec<Value> = ratings
            .iter()
            .enumerate()
            .filter_map(|(index, rating)| {
                let back = jiff::Span::new().days((points - 1 - index) as i64 * every);
                let day = today.checked_sub(back).ok()?;
                Some(json!([day.year(), day.month() - 1, day.day(), rating]))
            })
            .collect();
        json!({ "name": name, "points": points })
    };
    json!([
        series("Bullet", 7, 60, 1302, 12),
        series("Blitz", 11, 240, 1445, 3),
        series("Rapid", 13, 90, 1538, 8),
        series("Classical", 17, 12, 1610, 60),
        series("Puzzles", 19, 120, 1820, 6),
    ])
}

/// The account's latest games, newest first: mostly Blitz, a few Rapid, all openings sound.
/// A finished game of `account`'s against Bob from the set-up position `fen`, as Lichess's export
/// writes it: with White when `white`, its moves `sans` and its `winner` (none a draw).
pub fn set_up(
    id: &str,
    account: &str,
    white: bool,
    fen: &str,
    sans: &str,
    winner: Option<&str>,
) -> Value {
    let result = match winner {
        Some("white") => "1-0",
        Some(_) => "0-1",
        None => "1/2-1/2",
    };
    let you = json!({ "user": { "name": account, "id": account.to_lowercase() }, "rating": 1500 });
    let bob = json!({ "user": { "name": "Bob", "id": "bob" }, "rating": 1500 });
    let (players, names) = if white {
        (json!({ "white": you, "black": bob }), (account, "Bob"))
    } else {
        (json!({ "white": bob, "black": you }), ("Bob", account))
    };
    // Numbered as PGN numbers them, from move 1 with the side to move in `fen`.
    let black_first = fen.contains(" b ");
    let movetext: Vec<String> = sans
        .split_whitespace()
        .enumerate()
        .map(|(ply, san)| {
            let ply = ply + usize::from(black_first);
            match (ply % 2, ply) {
                (0, _) => format!("{}. {san}", ply / 2 + 1),
                (_, 1) if black_first => format!("1... {san}"),
                _ => san.to_string(),
            }
        })
        .collect();
    let mut game = json!({
        "id": id, "rated": false, "variant": "fromPosition", "speed": "blitz", "perf": "blitz",
        "createdAt": 1_761_091_200_000_i64, "lastMoveAt": 1_761_091_260_000_i64,
        "status": if winner.is_some() { "mate" } else { "draw" },
        "players": players, "initialFen": fen, "moves": sans,
        "pgn": format!(
            "[White \"{}\"]\n[Black \"{}\"]\n[Result \"{result}\"]\n[SetUp \"1\"]\n\
             [FEN \"{fen}\"]\n\n{} {result}\n",
            names.0,
            names.1,
            movetext.join(" ")
        ),
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    game
}

/// The showcase account's opponents, in turn.
const OPPONENTS: [&str; 12] = [
    "yrod_doma",
    "lore_puli",
    "Ohnooob",
    "khoinguyen2602",
    "PawnStormer",
    "quiet_bishop",
    "Mirela_K",
    "endgame_enjoyer",
    "TacticalTom",
    "zugzwang42",
    "Nadia_R",
    "knightrider77",
];
/// The showcase games' openings: their moves, ECO code and name, in turn.
const LINES: [(&str, &str, &str); 4] = [
    (
        "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7",
        "C84",
        "Ruy Lopez: Closed",
    ),
    (
        "d4 d5 c4 e6 Nc3 Nf6 Bg5 Be7 e3 O-O",
        "D53",
        "Queen's Gambit Declined",
    ),
    (
        "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 a6",
        "B90",
        "Sicilian Defense: Najdorf",
    ),
    (
        "e4 e6 d4 d5 Nc3 Bb4 e5 c5 a3 Bxc3+",
        "C18",
        "French Defense: Winawer",
    ),
];
/// The showcase account's 40 games, newest first, against a dozen opponents in four openings.
pub(super) fn showcase_games(username: &str) -> Vec<Value> {
    let now = now_ms();
    let user = json!({ "name": username, "id": username.to_lowercase() });
    (0..40u64)
        .map(|index| showcase_game(&user, index, now))
        .collect()
}

/// The showcase account's game `index`, played by `user` some hours before `now`.
fn showcase_game(user: &Value, index: u64, now: u64) -> Value {
    const HOUR: u64 = 3_600_000;
    let opponent = OPPONENTS[index as usize % OPPONENTS.len()];
    let (moves, eco, opening) = LINES[index as usize % LINES.len()];
    let white = index.is_multiple_of(2);
    let outcome = [1, 0, 1, 2, 1, 0, 1, 1, 0, 1][index as usize % 10];
    let mine = 1445 - index as i64 * 3;
    let theirs = mine + [12, -30, 5, 44, -8, 21, -15, 3, 60, -22][index as usize % 10];
    let diff = match outcome {
        1 => 6,
        0 => -6,
        _ => 0,
    };
    let me = json!({ "user": user, "rating": mine - diff, "ratingDiff": diff });
    let them = json!({
        "user": { "name": opponent, "id": opponent.to_lowercase() },
        "rating": theirs,
        "ratingDiff": -diff,
    });
    let winner = match (outcome, white) {
        (2, _) => None,
        (1, true) | (0, false) => Some("white"),
        _ => Some("black"),
    };
    let rapid = index % 5 == 4;
    let created = now - (index * 7 + 2) * HOUR;
    let mut game = json!({
        "id": format!("Show{index:04}"),
        "rated": true,
        "variant": "standard",
        "speed": if rapid { "rapid" } else { "blitz" },
        "perf": if rapid { "rapid" } else { "blitz" },
        "createdAt": created,
        "lastMoveAt": created + 600_000,
        "status": if outcome == 2 { "draw" } else if index.is_multiple_of(3) { "mate" } else { "resign" },
        "players": if white {
            json!({ "white": me, "black": them })
        } else {
            json!({ "white": them, "black": me })
        },
        "opening": { "eco": eco, "name": opening, "ply": 10 },
        "moves": moves,
        "clock": if rapid {
            json!({ "initial": 600, "increment": 0, "totalTime": 600 })
        } else {
            json!({ "initial": 180, "increment": 2, "totalTime": 260 })
        },
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    // `pgnInJson`, as the export sends it: the moves numbered, under the players' tags.
    let result = match winner {
        Some("white") => "1-0",
        Some(_) => "0-1",
        None => "1/2-1/2",
    };
    let (white_name, black_name) = if white {
        (user["name"].as_str().unwrap_or_default(), opponent)
    } else {
        (opponent, user["name"].as_str().unwrap_or_default())
    };
    let movetext: Vec<String> = moves
        .split_whitespace()
        .enumerate()
        .map(|(ply, san)| {
            if ply % 2 == 0 {
                format!("{}. {san}", ply / 2 + 1)
            } else {
                san.to_string()
            }
        })
        .collect();
    game["pgn"] = json!(format!(
        "[White \"{white_name}\"]\n[Black \"{black_name}\"]\n[Result \"{result}\"]\n\n{} {result}\n",
        movetext.join(" ")
    ));
    game
}

pub(super) enum Showcase {
    Profile(String),
    History,
    Games(String),
}

/// What a public request asks of a showcase account, if it names one.
pub(super) fn showcase_public(stand: &super::Stand, path: &str) -> Option<Showcase> {
    let lower = path.to_lowercase();
    let (name, kind) = if let Some(rest) = lower.strip_prefix("/api/games/user/") {
        (rest.to_string(), 2)
    } else {
        let rest = lower.strip_prefix("/api/user/")?;
        match rest.split_once('/') {
            None => (rest.to_string(), 0),
            Some((name, "rating-history")) => (name.to_string(), 1),
            Some(_) => return None,
        }
    };
    let sessions = kchess_host::lock(&stand.sessions);
    let username = sessions.values().find_map(|session| {
        let session = session.lock();
        (session.showcase && session.username.to_lowercase() == name)
            .then(|| session.username.clone())
    })?;
    Some(match kind {
        0 => Showcase::Profile(username),
        1 => Showcase::History,
        _ => Showcase::Games(username),
    })
}
