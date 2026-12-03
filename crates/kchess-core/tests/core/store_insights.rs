//! Insights output parity and opening-family ordering (`store/insights.rs`).

use crate::support;

use kchess_contracts::types::{InsightsQuery, InsightsReport};
use kchess_core::store::{games, insights};
use serde_json::{Value, json};
use support::store::{Store, game, insights_query, list, profile};

#[derive(Clone, Copy, Default)]
struct Counts {
    total: usize,
    win: usize,
    loss: usize,
    draw: usize,
}

impl Counts {
    fn add(&mut self, result: &str) {
        self.total += 1;
        match result {
            "win" => self.win += 1,
            "loss" => self.loss += 1,
            _ => self.draw += 1,
        }
    }

    fn json(self) -> Value {
        json!({ "total": self.total, "win": self.win, "loss": self.loss, "draw": self.draw })
    }
}

fn fresh() -> Store {
    let store = profile();
    store.exec("INSERT INTO accounts (username, connected) VALUES ('Alice', 1)");
    store
}

fn save_games(store: &Store, games: Vec<Value>) {
    store
        .write(|c| games::save_games(c.host, c.db, "Alice", list(&json!(games)), Some(1)))
        .expect("saveGames");
}

fn insights(store: &Store) -> Value {
    store
        .read(|c| {
            insights::insights(
                c.host,
                c.db,
                &insights_query(&json!({ "account": "Alice" })),
                kchess_core::time::now_ms() as f64,
            )
        })
        .expect("insights")
}

/// UTC milliseconds from a Gregorian civil date.
fn epoch_ms(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    (((days * 24 + hour) * 60 + minute) * 60) * 1000
}

#[test]
fn combined_local_time_matches_the_original_weekday_and_hour_results_at_boundaries() {
    let store = fresh();
    let mut games = Vec::new();
    let mut index = 0;
    // Include half-hour samples around Japan's historical spring/autumn DST periods and modern
    // dates. The direct SQL below is the pre-change two-expression oracle in the active host zone.
    for year in 1948..=1951 {
        for (month, day) in [(5, 1), (9, 10)] {
            let center = epoch_ms(year, month, day, 0, 0);
            for half_hour in -48..=48 {
                let created_at = center + half_hour * 30 * 60_000;
                let winner = match index % 3 {
                    0 => json!("white"),
                    1 => json!("black"),
                    _ => Value::Null,
                };
                games.push(game(
                    &format!("Timezone{index:04}"),
                    &[("createdAt", json!(created_at)), ("winner", winner)],
                ));
                index += 1;
            }
        }
    }
    for hour in 0..48 {
        let created_at = epoch_ms(2026, 3, 8, 0, 0) + hour * 30 * 60_000;
        games.push(game(
            &format!("Timezone{index:04}"),
            &[("createdAt", json!(created_at))],
        ));
        index += 1;
    }
    save_games(&store, games);

    let oracle = store.rows(
        "SELECT
           CAST(strftime('%w', createdAt / 1000, 'unixepoch', 'localtime') AS INTEGER) AS weekday,
           CAST(strftime('%H', createdAt / 1000, 'unixepoch', 'localtime') AS INTEGER) AS hour,
           CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END AS result
         FROM games WHERE account = 'Alice' AND status NOT IN ('created', 'started')
         ORDER BY createdAt DESC LIMIT 20000",
    );
    let mut weekdays = [Counts::default(); 7];
    let mut hours = [Counts::default(); 24];
    for row in &oracle {
        let result = row["result"].as_str().expect("result");
        weekdays[row["weekday"].as_u64().expect("weekday") as usize].add(result);
        hours[row["hour"].as_u64().expect("hour") as usize].add(result);
    }

    let report = insights(&store);
    assert_eq!(report["total"], json!(oracle.len()));
    assert_eq!(
        report["byWeekday"],
        json!(weekdays.into_iter().map(Counts::json).collect::<Vec<_>>())
    );
    assert_eq!(
        report["byHour"],
        json!(hours.into_iter().map(Counts::json).collect::<Vec<_>>())
    );
}

#[test]
fn repeated_timestamps_share_a_calendar_value_without_changing_report_order() {
    let store = fresh();
    let mut games = Vec::new();
    for minute in 0..24 {
        // Multiple games can share one server timestamp. Reuse exact values around a historical
        // Tokyo DST transition so the cache key remains the original instant, not a UTC bucket.
        let created_at = epoch_ms(1950, 9, 10, 0, 0) + minute * 30 * 60_000;
        for duplicate in 0..8 {
            let index = minute * 8 + duplicate;
            let winner = match index % 3 {
                0 => json!("white"),
                1 => json!("black"),
                _ => Value::Null,
            };
            games.push(game(
                &format!("Repeated{index:04}"),
                &[
                    ("createdAt", json!(created_at)),
                    ("winner", winner),
                    (
                        "color",
                        json!(if index % 2 == 0 { "white" } else { "black" }),
                    ),
                ],
            ));
        }
    }
    save_games(&store, games);

    // The previous per-row SQLite expression is the oracle for both calendar counts and
    // newest-first result ordering used by streak calculations.
    let oracle = store.rows(
        "SELECT id, createdAt,
           CAST(strftime('%w', createdAt / 1000, 'unixepoch', 'localtime') AS INTEGER) AS weekday,
           CAST(strftime('%H', createdAt / 1000, 'unixepoch', 'localtime') AS INTEGER) AS hour,
           CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END AS result
         FROM games WHERE account = 'Alice' AND status NOT IN ('created', 'started')
         ORDER BY createdAt DESC LIMIT 20000",
    );
    let mut weekdays = [Counts::default(); 7];
    let mut hours = [Counts::default(); 24];
    let mut longest_win = 0;
    let mut longest_loss = 0;
    let mut run = 0;
    let mut run_kind = "";
    for row in &oracle {
        let result = row["result"].as_str().expect("result");
        weekdays[row["weekday"].as_u64().expect("weekday") as usize].add(result);
        hours[row["hour"].as_u64().expect("hour") as usize].add(result);
    }
    for row in oracle.iter().rev() {
        let result = row["result"].as_str().expect("result");
        if result == run_kind {
            run += 1;
        } else {
            run_kind = result;
            run = 1;
        }
        if run_kind == "win" {
            longest_win = longest_win.max(run);
        }
        if run_kind == "loss" {
            longest_loss = longest_loss.max(run);
        }
    }
    let current = match run_kind {
        "win" => run as i64,
        "loss" => -(run as i64),
        _ => 0,
    };

    let report = insights(&store);
    assert_eq!(report["total"], json!(oracle.len()));
    assert_eq!(
        report["byWeekday"],
        json!(weekdays.into_iter().map(Counts::json).collect::<Vec<_>>())
    );
    assert_eq!(
        report["byHour"],
        json!(hours.into_iter().map(Counts::json).collect::<Vec<_>>())
    );
    assert_eq!(
        report["streaks"],
        json!({ "longestWin": longest_win, "longestLoss": longest_loss, "current": current })
    );
}

#[test]
fn many_opening_families_keep_first_seen_order_for_equal_counts() {
    let store = fresh();
    let family_count = 1_024;
    let mut games = Vec::with_capacity(family_count * 2);
    for family in 0..family_count {
        for variation in ["line A", "line B"] {
            let index = games.len();
            games.push(game(
                &format!("Opening{index:04}"),
                &[
                    (
                        "createdAt",
                        json!(1_700_000_000_000_i64 + index as i64 * 1_000),
                    ),
                    ("opening", json!(format!("Family {family:04}: {variation}"))),
                ],
            ));
        }
    }
    save_games(&store, games);

    let report = insights(&store);
    assert_eq!(report["total"], json!(family_count * 2));
    let openings = report["byOpening"].as_array().expect("opening families");
    assert_eq!(openings.len(), 25);
    for (index, opening) in openings.iter().enumerate() {
        assert_eq!(opening["name"], json!(format!("Family {index:04}")));
        assert_eq!(opening["record"]["total"], json!(2));
        assert_eq!(opening["asWhite"], json!(2));
    }
}

/// Variant games stay out of the standard figures, are listed to choose, and each variant reports
/// its own games.
#[test]
fn variant_games_are_counted_apart_from_standard_chess() {
    let store = fresh();
    save_games(
        &store,
        vec![
            game("Standard01", &[]),
            game("Standard02", &[("winner", json!("black"))]),
            game("House00001", &[("perf", json!("crazyhouse"))]),
            game("Nine600001", &[("perf", json!("chess960"))]),
            game("Nine600002", &[("perf", json!("chess960"))]),
        ],
    );
    let standard = insights(&store);
    assert_eq!(standard["total"], json!(2));
    assert_eq!(standard["record"]["loss"], json!(1));
    // In KChess's order, whichever came first.
    assert_eq!(standard["variants"], json!(["chess960", "crazyhouse"]));

    let only = |variant: &str| {
        store
            .read(|c| {
                insights::insights(
                    c.host,
                    c.db,
                    &insights_query(&json!({ "account": "Alice", "variant": variant })),
                    kchess_core::time::now_ms() as f64,
                )
            })
            .expect("insights")
    };
    assert_eq!(only("chess960")["total"], json!(2));
    assert_eq!(only("crazyhouse")["total"], json!(1));
    assert_eq!(only("standard")["total"], json!(2));
    assert_eq!(only("atomic")["total"], json!(0));
}

const NOW: f64 = 1_800_000_000_000.0;
const DAY: f64 = 86_400_000.0;

/// The typed report for `query`, as of `NOW`.
fn report(store: &Store, query: Value) -> InsightsReport {
    report_of(store, &insights_query(&query))
}

fn report_of(store: &Store, query: &InsightsQuery) -> InsightsReport {
    store
        .db
        .read(|c| insights::insights(c.host, c.db, query, NOW))
        .expect("insights")
}

/// "The last n days" counts the games since n days before now; none counts them all, and so
/// does 0, which the store reads as none (the facade's check refuses it).
#[test]
fn the_last_days_filter_keeps_the_games_since_that_many_days_ago() {
    let store = fresh();
    save_games(
        &store,
        vec![
            game("TwoDaysAg", &[("createdAt", json!(NOW - 2.0 * DAY))]),
            game("TenDaysAg", &[("createdAt", json!(NOW - 10.0 * DAY))]),
        ],
    );
    for (days, total) in [(None, 2), (Some(0), 2), (Some(5), 1), (Some(20), 2)] {
        let query = InsightsQuery {
            days,
            ..insights_query(&json!({ "account": "Alice" }))
        };
        assert_eq!(report_of(&store, &query).total, total, "days {days:?}");
    }
}

/// Accuracy averages the reviewed games that have a figure, and mistakes are per reviewed game;
/// with no figure at all, there is no average.
#[test]
fn accuracy_averages_the_reviewed_games_that_have_a_figure() {
    let store = fresh();
    save_games(
        &store,
        vec![
            game("Reviewed1", &[("createdAt", json!(NOW - 3.0))]),
            game("Reviewed2", &[("createdAt", json!(NOW - 2.0))]),
            game(
                "Reviewed3",
                &[("createdAt", json!(NOW - 1.0)), ("color", json!("black"))],
            ),
        ],
    );
    let summaries = [
        (
            "Reviewed1",
            json!({ "white": { "accuracy": 90, "acpl": 20, "inaccuracy": 1, "mistake": 2, "blunder": 3 } }),
        ),
        (
            "Reviewed2",
            json!({ "white": { "accuracy": 70, "acpl": 40, "inaccuracy": 2, "blunder": 1 } }),
        ),
        ("Reviewed3", json!({ "black": { "inaccuracy": 1 } })),
    ];
    for (game, summary) in &summaries {
        store.exec(&format!(
            "INSERT INTO reviews (key, source, complete, depth, data, summary, updatedAt)
               VALUES ('{game}-review', 'local', 1, 18, '{{}}', '{summary}', 1);
             INSERT INTO game_reviews VALUES ('{game}', '{game}-review');"
        ));
    }
    let accuracy = report(&store, json!({ "account": "Alice" }))
        .accuracy
        .expect("accuracy");
    assert_eq!(accuracy.games, 3);
    assert_eq!(accuracy.average, Some(80.0));
    assert_eq!(accuracy.acpl, Some(30.0));
    assert_eq!(
        (
            accuracy.per_game.inaccuracy,
            accuracy.per_game.mistake,
            accuracy.per_game.blunder
        ),
        (4.0 / 3.0, 2.0 / 3.0, 4.0 / 3.0)
    );

    store.exec("DELETE FROM game_reviews WHERE gameId != 'Reviewed3'");
    let accuracy = report(&store, json!({ "account": "Alice" }))
        .accuracy
        .expect("accuracy");
    assert_eq!(accuracy.games, 1);
    assert_eq!((accuracy.average, accuracy.acpl), (None, None));
}

/// A PGN of 41 moves shuffling the knights from 200 seconds each: White's clock reads `200 - 2k`
/// after its k-th move, Black's `200 - k`, or every clock reads 200 when `idle`.
fn clocked_pgn(idle: bool) -> String {
    let shuffle = ["Nf3", "Nf6", "Ng1", "Ng8"];
    let mut pgn = String::from("[TimeControl \"200+0\"]\n\n");
    for ply in 0..82 {
        let k = ply / 2 + 1;
        let spent = if ply % 2 == 0 { 2 * k } else { k };
        let clock = if idle { 200 } else { 200 - spent };
        if ply % 2 == 0 {
            pgn.push_str(&format!("{k}. "));
        }
        pgn.push_str(&format!(
            "{} {{ [%clk 0:{:02}:{:02}] }} ",
            shuffle[ply % 4],
            clock / 60,
            clock % 60
        ));
    }
    pgn.push_str("1-0");
    pgn
}

/// Time use averages each phase's seconds per move and each move's clock over the games that
/// reached it, as a percentage of the start.
#[test]
fn time_use_averages_seconds_per_move_and_clocks_over_the_games() {
    let store = fresh();
    let pgn = clocked_pgn(false);
    save_games(
        &store,
        vec![
            game("Clocked01", &[("pgn", json!(pgn))]),
            game("Clocked02", &[("pgn", json!(pgn))]),
        ],
    );
    let time = report(&store, json!({ "account": "Alice" }))
        .time_use
        .expect("time use");
    assert_eq!((time.games, time.spare.win, time.trouble.total), (2, 2, 0));
    assert_eq!(
        time.phases.iter().map(|phase| phase.moves).sum::<i64>(),
        82,
        "41 moves in each game"
    );
    for phase in &time.phases {
        assert_eq!(phase.seconds, 2.0, "{:?}", phase.phase);
        let share = phase.share.expect("a share of the time");
        assert!(
            (share - 100.0 * phase.moves as f64 / 82.0).abs() < 1e-9,
            "{:?}: {share}",
            phase.phase
        );
    }
    let clocks: Vec<_> = time
        .clock_at
        .iter()
        .map(|at| (at.at_move, at.games, at.player, at.opponent))
        .collect();
    assert_eq!(clocks, [(20, 2, 80.0, 90.0), (40, 2, 60.0, 80.0)]);
    assert_eq!(time.blunders, None);

    // Moves that took no time at all have no share of it.
    let store = fresh();
    save_games(
        &store,
        vec![game("Instant01", &[("pgn", json!(clocked_pgn(true)))])],
    );
    let time = report(&store, json!({ "account": "Alice" }))
        .time_use
        .expect("time use");
    assert!(!time.phases.is_empty());
    for phase in &time.phases {
        assert_eq!(
            (phase.seconds, phase.share),
            (0.0, None),
            "{:?}",
            phase.phase
        );
    }
}

/// Endgames by their first position at the player's move the tablebases decide: a won KR vs K
/// converted once and let go once (its position listed), a drawn K vs KR held once and lost
/// once. Games that start from a set-up position replay from their PGN's `FEN`; without the
/// tables nothing is decided, and a variant has no endgames.
#[test]
fn endgames_count_the_won_and_drawn_positions_by_their_pieces() {
    use shakmaty::Chess;
    use shakmaty_syzygy::Tablebase;

    const WON: &str = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    const DRAWN: &str = "8/8/8/8/8/8/kR6/4K3 b - - 0 1";
    let store = fresh();
    let set_up = |id: &str, fen: &str, color: &str, winner: Value, moves: &str, day: f64| {
        game(
            id,
            &[
                ("createdAt", json!(NOW - day * DAY)),
                ("color", json!(color)),
                ("winner", winner),
                ("status", json!("draw")),
                ("moves", json!(moves)),
                (
                    "pgn",
                    json!(format!(
                        "[Event \"Casual\"]\n[SetUp \"1\"]\n[FEN \"{fen}\"]\n\n{moves} *\n"
                    )),
                ),
            ],
        )
    };
    save_games(
        &store,
        vec![
            set_up("Converted", WON, "white", json!("white"), "Ra8 Kc2", 1.0),
            set_up("WinLetGo", WON, "white", Value::Null, "Ra2+ Kxa2", 2.0),
            set_up("Held", DRAWN, "black", Value::Null, "Kxb2", 3.0),
            set_up("DrawLetGo", DRAWN, "black", json!("white"), "Ka3 Rb8", 4.0),
            game("Opening", &[("moves", json!("e4 e5"))]),
        ],
    );
    let mut tables = Tablebase::<Chess>::new();
    tables
        .add_directory(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../kchess-core-store/src/tablebase/fixtures"),
        )
        .expect("the fixture tables");
    let endgames = |query: Value, tables: Option<&Tablebase<Chess>>| {
        let query = insights_query(&query);
        store
            .db
            .read(|c| insights::replayed_games(c.db, &query, NOW, tables))
            .expect("endgames")
            .0
    };
    let report = endgames(json!({ "account": "Alice" }), Some(&tables)).expect("standard");
    assert_eq!(
        json!(report),
        json!({
            "tables": true,
            "games": 5,
            "won": [{
                "material": "KR vs K",
                "record": { "total": 2, "win": 1, "loss": 0, "draw": 1 },
                "letGo": [WON],
            }],
            "drawn": [{
                "material": "K vs KR",
                "record": { "total": 2, "win": 0, "loss": 1, "draw": 1 },
                "letGo": [DRAWN],
            }],
        })
    );
    let none = endgames(json!({ "account": "Alice" }), None).expect("standard");
    assert_eq!(
        json!(none),
        json!({ "tables": false, "games": 0, "won": [], "drawn": [] })
    );
    assert_eq!(
        endgames(
            json!({ "account": "Alice", "variant": "atomic" }),
            Some(&tables)
        ),
        None
    );
}

/// Pawn structures by who had them: the same isolated queen pawn counts as yours in the game
/// you had it and as theirs in the game your opponent had it; one traded off at once counts in
/// neither. They need no tablebases, and a variant has none.
#[test]
fn structures_count_the_games_each_side_kept_one() {
    const ISOLATED: &str = "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
    const TRADED: &str = "r1bq1rk1/pp2bppp/2n2n2/4p3/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
    // Castling rights only Chess960's rules allow, with the king on f1.
    const FISCHER: &str = "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/1RBQ1K1R w KQ - 0 1";
    let store = fresh();
    let set_up = |id: &str, fen: &str, color: &str, winner: Value, moves: &str, day: f64| {
        game(
            id,
            &[
                ("createdAt", json!(NOW - day * DAY)),
                ("color", json!(color)),
                ("winner", winner),
                ("moves", json!(moves)),
                (
                    "pgn",
                    json!(format!(
                        "[Event \"Casual\"]\n[SetUp \"1\"]\n[FEN \"{fen}\"]\n\n{moves} *\n"
                    )),
                ),
            ],
        )
    };
    save_games(
        &store,
        vec![
            set_up(
                "Yours",
                ISOLATED,
                "white",
                json!("white"),
                "Re1 Nb4 Bb1 b6",
                1.0,
            ),
            set_up(
                "Theirs",
                ISOLATED,
                "black",
                Value::Null,
                "Re1 Nb4 Bb1 b6",
                2.0,
            ),
            // A game from a Chess960 start once went unreplayed.
            set_up(
                "Fischer",
                FISCHER,
                "white",
                json!("white"),
                "h3 Nb4 Bb5 b6",
                1.5,
            ),
            set_up(
                "Traded",
                TRADED,
                "white",
                json!("black"),
                "dxe5 Nxe5 Nxe5 Qd4 Re1",
                3.0,
            ),
        ],
    );
    let structures = |query: Value| {
        let query = insights_query(&query);
        store
            .db
            .read(|c| insights::replayed_games(c.db, &query, NOW, None))
            .expect("structures")
            .1
    };
    let report = structures(json!({ "account": "Alice" })).expect("standard");
    assert_eq!(
        json!(report),
        json!({
            "games": 4,
            "yours": [{
                "structure": "isolatedQueenPawn",
                "record": { "total": 2, "win": 2, "loss": 0, "draw": 0 },
            }],
            "theirs": [{
                "structure": "isolatedQueenPawn",
                "record": { "total": 1, "win": 0, "loss": 0, "draw": 1 },
            }],
        })
    );
    assert_eq!(
        structures(json!({ "account": "Alice", "variant": "atomic" })),
        None
    );
}

/// A white knight on b5 forks the king and the rook with Nc7+; the start of the reviews below.
const FORK_FEN: &str = "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1";

/// A finished local review of `game` from `FORK_FEN` where White's first move, a2a3, throws
/// away Nc7+ (a blunder: from +6 to level), and Black's reply is the engine's.
fn store_fork_review(store: &Store, game: &str) {
    let fork = json!({ "cp": 600, "best": "b5c7", "pv": ["b5c7", "e8d7", "c7a8"], "depth": 20 });
    let data = json!({
        "key": format!("{game}-review"), "fen": FORK_FEN, "moves": ["a2a3", "h7h6"],
        "source": "local", "depth": 20, "complete": true, "updatedAt": 1,
        "evals": [fork, { "cp": 0, "best": "h7h6", "depth": 20 }, { "cp": 0, "depth": 20 }],
    });
    store.exec(&format!(
        "INSERT INTO reviews (key, source, complete, depth, data, summary, updatedAt)
           VALUES ('{game}-review', 'local', 1, 20, '{data}', '{{}}', 1);
         INSERT INTO game_reviews VALUES ('{game}', '{game}-review');"
    ));
}

/// Tactics count the kind behind each of the player's mistakes and blunders over the reviewed
/// games, and the results of the games each kind was in; a game the player had Black in names
/// none of White's.
#[test]
fn tactics_count_the_kinds_behind_the_players_mistakes() {
    use kchess_contracts::types::{GameRecord, MissedTactic};
    let store = fresh();
    save_games(
        &store,
        vec![
            game("Forked01", &[("createdAt", json!(NOW - 3.0))]),
            game(
                "Forked02",
                &[("createdAt", json!(NOW - 2.0)), ("winner", json!("black"))],
            ),
            game(
                "AsBlack1",
                &[("createdAt", json!(NOW - 1.0)), ("color", json!("black"))],
            ),
            game("Unseen01", &[("createdAt", json!(NOW - 4.0))]),
        ],
    );
    for game in ["Forked01", "Forked02", "AsBlack1"] {
        store_fork_review(&store, game);
    }
    let tactics = report(&store, json!({ "account": "Alice" }))
        .tactics
        .expect("tactics");
    assert_eq!(tactics.games, 3);
    assert_eq!(tactics.kinds.len(), 1, "{tactics:?}");
    let kind = &tactics.kinds[0];
    assert_eq!((kind.tactic, kind.moves), (MissedTactic::MissedFork, 2));
    assert_eq!(
        kind.record,
        GameRecord {
            total: 2,
            win: 1,
            loss: 1,
            draw: 0
        }
    );
    // Without a reviewed game there is nothing to count.
    store.exec("DELETE FROM game_reviews");
    assert_eq!(report(&store, json!({ "account": "Alice" })).tactics, None);
}

/// Practising a kind adds drills of that kind alone, from the player's side of the reviewed
/// games in the filter, once each; another kind adds none, and a review that cannot be analysed
/// is left out rather than failing the rest.
#[test]
fn practising_a_tactic_adds_drills_of_that_kind_alone() {
    use kchess_contracts::types::MissedTactic;
    use kchess_core::store::library;
    let store = fresh();
    save_games(
        &store,
        vec![
            game("Forked01", &[("createdAt", json!(NOW - 2.0))]),
            game(
                "AsBlack1",
                &[("createdAt", json!(NOW - 1.0)), ("color", json!("black"))],
            ),
            game("Broken01", &[("createdAt", json!(NOW))]),
        ],
    );
    for game in ["Forked01", "AsBlack1"] {
        store_fork_review(&store, game);
    }
    let broken = json!({
        "key": "Broken01-review", "fen": "not a position", "moves": ["a2a3"],
        "source": "local", "depth": 20, "complete": true, "updatedAt": 1,
        "evals": [{ "cp": 0 }, { "cp": 0 }],
    });
    store.exec(&format!(
        "INSERT INTO reviews (key, source, complete, depth, data, summary, updatedAt)
           VALUES ('Broken01-review', 'local', 1, 20, '{broken}', '{{}}', 1);
         INSERT INTO game_reviews VALUES ('Broken01', 'Broken01-review');"
    ));
    let query = insights_query(&json!({ "account": "Alice" }));
    let practise = |tactic| {
        store
            .db
            .write(|c| library::practise_tactic(c.host, c.db, &query, tactic, NOW))
            .expect("practise")
    };
    let none = practise(MissedTactic::Hanging);
    assert_eq!((none.added, none.items.len()), (0, 0));
    let forks = practise(MissedTactic::MissedFork);
    assert_eq!(forks.added, 1);
    let drill = &forks.items[0];
    assert_eq!(drill.id, "Forked01-review:0");
    assert_eq!(drill.tactic, Some(MissedTactic::MissedFork));
    assert_eq!(drill.solution, ["b5c7", "e8d7", "c7a8"]);
    assert_eq!(practise(MissedTactic::MissedFork).added, 0, "once each");
}

/// A drill saved before drills named their tactic learns it when its review is read again,
/// whether by adding the game's mistakes or by practising that kind.
#[test]
fn a_saved_drill_learns_the_tactic_behind_it() {
    use kchess_contracts::types::MissedTactic;
    use kchess_core::store::library;
    let store = fresh();
    save_games(&store, vec![game("Forked01", &[("createdAt", json!(NOW))])]);
    store_fork_review(&store, "Forked01");
    let add = || {
        store
            .db
            .write(|c| library::add_mistakes(c.host, c.db, "Forked01-review", None, NOW))
            .expect("add")
    };
    let added = add();
    assert_eq!(added.items[0].tactic, Some(MissedTactic::MissedFork));
    // As an older release saved it.
    let mut old = added.items[0].clone();
    old.tactic = None;
    let doc = json!({ "version": 1, "items": [old] });
    store.exec(&format!(
        "UPDATE documents SET body = '{doc}' WHERE key = 'mistakes'"
    ));
    let stored = store
        .db
        .read(|c| kchess_core::store::library_import::library(c.host, c.db, NOW))
        .expect("library");
    assert_eq!(
        stored.mistakes[0].tactic, None,
        "saved as an older release did"
    );
    let again = add();
    assert_eq!(again.added, 0);
    assert_eq!(again.items[0].tactic, Some(MissedTactic::MissedFork));
}
