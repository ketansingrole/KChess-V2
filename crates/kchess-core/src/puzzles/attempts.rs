//! The local training log in `puzzles.db`: every Practice, Downloaded and Rated attempt, kept by
//! the puzzle service alone. Totals and the day streak are derived from the log each time, never
//! kept as counters of their own. Deleting the downloaded puzzles leaves the log alone.

use kchess_contracts::types::{
    Puzzle, PuzzleAttempt, PuzzleAttemptInput, PuzzleCard, PuzzleProgress, PuzzleProgressQuery,
    PuzzleTotals, PuzzleWrongMove,
};
use rusqlite::{Connection, Row, params};

use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::variant::Variant;

use kchess_domain::trainer::puzzle_progress::{
    Outcome, Verdict, classify, day_streak, moves, review_card,
};

/// Appended migration: the attempt log. Later changes append to it; nothing here is rewritten.
pub(crate) fn create_schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS puzzle_attempts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  day TEXT NOT NULL,
  puzzle_id TEXT NOT NULL,
  fen TEXT NOT NULL,
  last_move TEXT,
  solution TEXT NOT NULL,
  rating INTEGER NOT NULL,
  themes TEXT NOT NULL,
  game_id TEXT,
  mode TEXT NOT NULL,
  retry INTEGER NOT NULL,
  outcome TEXT NOT NULL,
  hinted INTEGER NOT NULL,
  found INTEGER NOT NULL,
  total INTEGER NOT NULL,
  tried INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_day ON puzzle_attempts(day);",
    )
    .sql()?;
    // Appended migration: what was played at each wrong first try, as `index:uci` words.
    let has_wrong_moves = db
        .prepare("SELECT 1 FROM pragma_table_info('puzzle_attempts') WHERE name = 'wrong_moves'")
        .and_then(|mut statement| statement.exists([]))
        .sql()?;
    if !has_wrong_moves {
        db.execute_batch(
            "ALTER TABLE puzzle_attempts ADD COLUMN wrong_moves TEXT NOT NULL DEFAULT ''",
        )
        .sql()?;
    }
    // Appended migration: each puzzle's attempts, for when a missed one comes back.
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_puzzle ON puzzle_attempts(puzzle_id);",
    )
    .sql()?;
    // Appended migration: first attempts by day and outcome, holding the moves each counted, so
    // progress reads its totals and day streak from this index alone, and a day's totals only
    // that day's; and the attempts by outcome, so the review schedule finds the missed puzzles
    // without reading the whole log.
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_first
           ON puzzle_attempts(retry, day, outcome, found, tried);
         CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_outcome
           ON puzzle_attempts(outcome, puzzle_id);",
    )
    .sql()?;
    Ok(())
}

/// How many attempts a recorded attempt's progress lists: the training page's strip.
pub(crate) const RECENT: u32 = 10;

/// Keep `attempt` (classified here, as the session did), at `at` ms since the epoch.
pub(crate) fn record(db: &Connection, attempt: &PuzzleAttemptInput, at: i64) -> Result<()> {
    let verdict = Verdict {
        win: attempt.win,
        revealed: attempt.revealed,
        hinted: attempt.hinted,
        found: attempt.found,
        wrong: attempt.wrong,
        total: attempt.total,
    };
    let outcome = classify(&verdict);
    let (found, tried) = moves(outcome, &verdict);
    let puzzle = &attempt.puzzle;
    let wrong_moves: Vec<String> = attempt
        .wrong_moves
        .iter()
        .flatten()
        .map(|entry| format!("{}:{}", entry.index, entry.uci))
        .collect();
    db.execute(
        "INSERT INTO puzzle_attempts (at, day, puzzle_id, fen, last_move, solution, rating, themes,
            game_id, mode, retry, outcome, hinted, found, total, tried, wrong_moves)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            at,
            attempt.day,
            puzzle.id,
            puzzle.fen,
            puzzle.last_move,
            puzzle.solution.join(" "),
            puzzle.rating as i64,
            puzzle.themes.join(" "),
            puzzle.game_id,
            attempt.mode.as_str(),
            attempt.retry,
            outcome.name(),
            attempt.hinted,
            found,
            attempt.total.max(found),
            tried,
            wrong_moves.join(" "),
        ],
    )
    .sql()?;
    Ok(())
}

fn words(text: &str) -> Vec<&str> {
    text.split(' ').filter(|word| !word.is_empty()).collect()
}

fn attempt_from(row: &Row<'_>) -> rusqlite::Result<PuzzleAttempt> {
    let solution: String = row.get("solution")?;
    let themes: String = row.get("themes")?;
    let owned = |text: &str| words(text).into_iter().map(str::to_owned).collect();
    let puzzle = Puzzle {
        id: row.get("puzzle_id")?,
        fen: row.get("fen")?,
        last_move: row.get("last_move")?,
        solution: owned(&solution),
        rating: row.get::<_, i64>("rating")? as f64,
        themes: owned(&themes),
        plays: None,
        game_id: row.get("game_id")?,
        variant: Variant::Standard,
    };
    let wrong_moves: String = row.get("wrong_moves")?;
    let wrong_moves: Vec<PuzzleWrongMove> = words(&wrong_moves)
        .into_iter()
        .filter_map(|word| {
            let (index, uci) = word.split_once(':')?;
            Some(PuzzleWrongMove {
                index: index.parse().ok()?,
                uci: uci.to_owned(),
            })
        })
        .collect();
    let found: u32 = row.get("found")?;
    Ok(PuzzleAttempt {
        id: row.get("id")?,
        at: row.get("at")?,
        day: row.get("day")?,
        puzzle,
        mode: word_column(row, "mode")?,
        retry: row.get("retry")?,
        outcome: word_column(row, "outcome")?,
        hinted: row.get("hinted")?,
        found,
        wrong: row.get::<_, u32>("tried")?.saturating_sub(found),
        total: row.get("total")?,
        wrong_moves: (!wrong_moves.is_empty()).then_some(wrong_moves),
    })
}

/// A word column read as its wire enum; a word no build of KChess writes is an error.
fn word_column<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: &str) -> rusqlite::Result<T> {
    let word: String = row.get(column)?;
    serde_json::from_value(serde_json::Value::String(word)).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })
}

/// The totals of first attempts by outcome on one day. Kept apart from [`ALL_TOTALS`]: a
/// `?1 IS NULL OR day = ?1` filter would let neither use an index.
const DAY_TOTALS: &str = "SELECT outcome, COUNT(*), SUM(found), SUM(tried) FROM puzzle_attempts
     WHERE retry = 0 AND day = ?1 GROUP BY outcome";

/// The totals of first attempts by outcome, of every day.
const ALL_TOTALS: &str = "SELECT outcome, COUNT(*), SUM(found), SUM(tried) FROM puzzle_attempts
     WHERE retry = 0 GROUP BY outcome";

/// The days with a first attempt solved: what the day streak counts.
const SOLVED_DAYS: &str = "SELECT DISTINCT day FROM puzzle_attempts
     WHERE retry = 0 AND outcome IN ('solved', 'hinted')";

/// Every attempt at a puzzle missed at least once (not solved: partial, missed or revealed, the
/// outcomes besides solved and hinted that a build writes), in the order they were played.
const MISSED_PUZZLES: &str = "SELECT * FROM puzzle_attempts WHERE puzzle_id IN
       (SELECT puzzle_id FROM puzzle_attempts WHERE outcome IN ('partial', 'missed', 'revealed'))
     ORDER BY puzzle_id, at, id";

/// The totals of first attempts, of one day or of all.
fn totals(db: &Connection, day: Option<&str>) -> Result<PuzzleTotals> {
    let mut statement = db
        .prepare(if day.is_some() {
            DAY_TOTALS
        } else {
            ALL_TOTALS
        })
        .sql()?;
    let rows = statement
        .query_map(rusqlite::params_from_iter(day), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .sql()?;
    let (mut attempts, mut found, mut tried) = (0, 0, 0);
    let mut by = [0i64; 5];
    for row in rows {
        let (outcome, count, moves_found, moves_tried) = row.sql()?;
        let Some(outcome) = Outcome::parse(&outcome) else {
            continue;
        };
        by[outcome as usize] += count;
        attempts += count;
        found += moves_found;
        tried += moves_tried;
    }
    Ok(PuzzleTotals {
        attempts,
        solved: by[Outcome::Solved as usize],
        hinted: by[Outcome::Hinted as usize],
        partial: by[Outcome::Partial as usize],
        missed: by[Outcome::Missed as usize],
        revealed: by[Outcome::Revealed as usize],
        moves_found: found,
        moves_tried: tried,
    })
}

/// `PuzzleProgress`: the newest `limit` attempts, the day streak as of `today`, and the totals.
pub(crate) fn progress(db: &Connection, query: &PuzzleProgressQuery) -> Result<PuzzleProgress> {
    let mut statement = db
        .prepare("SELECT * FROM puzzle_attempts ORDER BY id DESC LIMIT ?1")
        .sql()?;
    let recent = statement
        .query_map(params![query.limit], attempt_from)
        .sql()?
        .collect::<rusqlite::Result<Vec<PuzzleAttempt>>>()
        .sql()?;
    let mut statement = db.prepare(SOLVED_DAYS).sql()?;
    let days = statement
        .query_map([], |row| row.get::<_, String>(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<String>>>()
        .sql()?;
    let streak = day_streak(days.iter().map(String::as_str), &query.today);
    Ok(PuzzleProgress {
        recent,
        day_streak: streak.current,
        best_day_streak: streak.best,
        today: totals(db, Some(&query.today))?,
        all: totals(db, None)?,
    })
}

/// Every puzzle missed at least once (an attempt, first or retried, not solved), with the card
/// its attempts leave in order and the puzzle as its latest attempt kept it, the one due
/// soonest first.
pub(crate) fn schedule(db: &Connection) -> Result<Vec<PuzzleCard>> {
    let mut statement = db.prepare(MISSED_PUZZLES).sql()?;
    let rows = statement
        .query_map([], |row| {
            let outcome: String = row.get("outcome")?;
            Ok((attempt_from(row)?, outcome))
        })
        .sql()?;
    let mut puzzles: Vec<(Puzzle, Vec<(Outcome, f64)>)> = Vec::new();
    for row in rows {
        let (attempt, outcome) = row.sql()?;
        // `attempt_from` refuses an outcome no build writes, so this always parses.
        let Some(outcome) = Outcome::parse(&outcome) else {
            continue;
        };
        let answer = (outcome, attempt.at as f64);
        match puzzles.last_mut() {
            Some((puzzle, answers)) if puzzle.id == attempt.puzzle.id => {
                *puzzle = attempt.puzzle;
                answers.push(answer);
            }
            _ => puzzles.push((attempt.puzzle, vec![answer])),
        }
    }
    let mut cards: Vec<PuzzleCard> = puzzles
        .into_iter()
        .filter_map(|(puzzle, answers)| {
            Some(PuzzleCard {
                puzzle,
                card: review_card(answers)?,
            })
        })
        .collect();
    cards.sort_by(|a, b| a.card.due.total_cmp(&b.card.due));
    Ok(cards)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_contracts::types::PuzzleTrainMode;
    use serde_json::{Value, json};

    fn attempt(
        day: &str,
        win: bool,
        found: u32,
        revealed: bool,
        retry: bool,
    ) -> PuzzleAttemptInput {
        PuzzleAttemptInput {
            puzzle: Puzzle {
                id: "abc12".into(),
                fen: "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1".into(),
                last_move: Some("e7e8".into()),
                solution: vec!["d1d8".into()],
                rating: 1500.0,
                themes: vec!["mateIn1".into(), "short".into()],
                plays: None,
                game_id: None,
                variant: Variant::Standard,
            },
            mode: PuzzleTrainMode::Practice,
            retry,
            win,
            revealed,
            hinted: false,
            found,
            wrong: u32::from(!win && !revealed),
            total: 3,
            day: day.into(),
            wrong_moves: None,
        }
    }

    fn setup() -> Connection {
        let db = Connection::open_in_memory().expect("memory db");
        create_schema(&db).expect("schema");
        db
    }

    fn query(today: &str) -> PuzzleProgressQuery {
        PuzzleProgressQuery {
            today: today.into(),
            limit: 10,
        }
    }

    /// The plan SQLite makes for `sql`: one detail per step, reading "SEARCH <table> USING …
    /// (<constraints>)", "SCAN <table> [USING …]" or a step of its own (a temporary b-tree).
    fn plan(db: &Connection, sql: &str) -> Vec<String> {
        let mut statement = db
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("plan");
        // A day stands in for each parameter.
        let days = vec!["2026-10-19"; statement.parameter_count()];
        // Each row is (id, parent, notused, detail).
        statement
            .query_map(rusqlite::params_from_iter(days), |row| {
                row.get::<_, String>(3)
            })
            .expect("plan rows")
            .collect::<rusqlite::Result<_>>()
            .expect("plan rows")
    }

    fn progress_at(db: &Connection, today: &str) -> Value {
        serde_json::to_value(progress(db, &query(today)).expect("progress")).expect("json")
    }

    #[test]
    fn keeps_what_was_played_at_each_wrong_first_try() {
        let db = setup();
        let mut missed = attempt("2026-10-19", false, 1, false, false);
        missed.wrong_moves = Some(vec![
            PuzzleWrongMove {
                index: 0,
                uci: "d1d7".into(),
            },
            PuzzleWrongMove {
                index: 2,
                uci: "g1h1".into(),
            },
        ]);
        record(&db, &missed, 1).expect("record");
        record(&db, &attempt("2026-10-19", true, 3, false, false), 2).expect("record");
        let recent = progress_at(&db, "2026-10-19")["recent"].clone();
        assert!(recent[0].get("wrongMoves").is_none());
        assert_eq!(
            recent[1]["wrongMoves"],
            json!([{ "index": 0, "uci": "d1d7" }, { "index": 2, "uci": "g1h1" }])
        );
    }

    #[test]
    fn adds_the_wrong_moves_to_a_log_from_before_them() {
        let db = Connection::open_in_memory().expect("memory db");
        db.execute_batch(
            "CREATE TABLE puzzle_attempts (id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL,
               day TEXT NOT NULL, puzzle_id TEXT NOT NULL, fen TEXT NOT NULL, last_move TEXT,
               solution TEXT NOT NULL, rating INTEGER NOT NULL, themes TEXT NOT NULL, game_id TEXT,
               mode TEXT NOT NULL, retry INTEGER NOT NULL, outcome TEXT NOT NULL,
               hinted INTEGER NOT NULL, found INTEGER NOT NULL, total INTEGER NOT NULL,
               tried INTEGER NOT NULL);
             INSERT INTO puzzle_attempts (at, day, puzzle_id, fen, solution, rating, themes, mode,
               retry, outcome, hinted, found, total, tried)
             VALUES (1, '2026-10-19', 'abc12', '6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1', 'd1d8',
               1500, 'mateIn1', 'practice', 0, 'missed', 0, 0, 1, 1);",
        )
        .expect("earlier log");
        create_schema(&db).expect("migrated");
        create_schema(&db).expect("migrated again");
        let recent = progress_at(&db, "2026-10-19")["recent"].clone();
        assert_eq!(recent[0]["outcome"], "missed");
        assert!(recent[0].get("wrongMoves").is_none());
    }

    #[test]
    fn the_schema_is_appended_to_an_earlier_database() {
        let db = Connection::open_in_memory().expect("memory db");
        db.execute_batch("CREATE TABLE puzzles (id TEXT PRIMARY KEY);")
            .expect("old schema");
        create_schema(&db).expect("migrated");
        record(&db, &attempt("2026-10-19", true, 3, false, false), 1).expect("record");
        create_schema(&db).expect("migrated again");
        assert_eq!(progress_at(&db, "2026-10-19")["all"]["attempts"], 1);
    }
}
