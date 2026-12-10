//! Local scores for Storm, Streak, Rush and the practice drills.
//! Neither is ever sent anywhere.

use kchess_contracts::types::{
    Keyed, RunBest, RunCard, RunDetail, RunInput, RunKind, RunRecord, RunSaved, RunSummary,
};
use kchess_domain::training::repetition;
use rusqlite::{Connection, params};
use serde_json::{Map, Value};

use super::library::js_json;
use super::sql::Sql as _;
use crate::host::{Host, Level};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};

/// The most recent runs a summary lists.
const RECENT: i64 = 20;

/// The best score per variant, the recent runs and the total.
pub fn run_summary(host: &dyn Host, db: &Connection, kind: RunKind) -> Result<RunSummary> {
    let mut best = Keyed::default();
    let mut statement = db
        .prepare(
            "SELECT variant, MAX(score) AS score,
               (SELECT r2.playedAt FROM runs r2 WHERE r2.kind = r.kind AND r2.variant = r.variant
                 ORDER BY r2.score DESC, r2.playedAt ASC LIMIT 1) AS playedAt
             FROM runs r WHERE kind = ?1 GROUP BY variant",
        )
        .sql()?;
    let rows = statement
        .query_map(params![kind.as_str()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .sql()?;
    for row in rows {
        let (variant, score, played_at) = row.sql()?;
        best.0.push((variant, RunBest { score, played_at }));
    }

    let mut recent = Vec::new();
    let mut statement = db
        .prepare("SELECT id, kind, variant, score, detail, playedAt FROM runs WHERE kind = ?1 ORDER BY playedAt DESC, id DESC LIMIT ?2")
        .sql()?;
    let rows = statement
        .query_map(params![kind.as_str(), RECENT], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })
        .sql()?;
    for row in rows {
        let (id, variant, score, detail, played_at) = row.sql()?;
        // A detail that is not a JSON object reads as an empty one, and a value in it that is
        // not a number, word or flag is left out.
        let detail = match serde_json::from_str::<Map<String, Value>>(&detail) {
            Ok(detail) => Keyed(
                detail
                    .into_iter()
                    .filter_map(|(key, value)| Some((key, serde_json::from_value(value).ok()?)))
                    .collect(),
            ),
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "runs",
                    &format!("Run row has invalid detail JSON: {cause}"),
                );
                RunDetail::default()
            }
        };
        recent.push(RunRecord {
            id,
            kind,
            variant,
            score,
            detail,
            played_at,
        });
    }

    let total: i64 = db
        .query_row(
            "SELECT COUNT(*) AS n FROM runs WHERE kind = ?1",
            params![kind.as_str()],
            |row| row.get(0),
        )
        .sql()?;
    Ok(RunSummary {
        kind,
        best,
        recent,
        total,
    })
}

/// Record a run; `isBest` when it beats every earlier score of its variant.
pub fn save_run(host: &dyn Host, db: &Connection, run: &RunInput) -> Result<RunSaved> {
    let (kind, variant, score) = (run.kind.as_str(), run.variant.as_str(), run.score);
    let detail = js_json(&serde_json::to_value(&run.detail).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_RUN, cause)
    })?);
    let previous: Option<f64> = db
        .query_row(
            "SELECT MAX(score) AS score FROM runs WHERE kind = ?1 AND variant = ?2",
            params![kind, variant],
            |row| row.get(0),
        )
        .sql()?;
    db.execute(
        "INSERT INTO runs (kind, variant, score, detail, playedAt) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![kind, variant, score, detail, now_ms()],
    )
    .sql()?;
    let is_best = score > 0.0 && previous.is_none_or(|best| score > best);
    Ok(RunSaved {
        summary: run_summary(host, db, run.kind)?,
        is_best,
    })
}

/// The drills of `kind` missed at least once (a run that scored nothing), each with the card
/// its runs leave in order, the one due soonest first.
pub fn run_schedule(db: &Connection, kind: RunKind) -> Result<Vec<RunCard>> {
    let mut statement = db
        .prepare(
            "SELECT variant, score, playedAt FROM runs
             WHERE kind = ?1 AND variant IN
               (SELECT variant FROM runs WHERE kind = ?1 AND score <= 0)
             ORDER BY variant, playedAt, id",
        )
        .sql()?;
    let rows = statement
        .query_map(params![kind.as_str()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .sql()?;
    let mut answers: Vec<(String, Vec<(bool, f64)>)> = Vec::new();
    for row in rows {
        let (variant, score, played_at) = row.sql()?;
        let answer = (score > 0.0, played_at as f64);
        match answers.last_mut() {
            Some((last, list)) if *last == variant => list.push(answer),
            _ => answers.push((variant, vec![answer])),
        }
    }
    let mut cards: Vec<RunCard> = answers
        .into_iter()
        .filter_map(|(variant, answers)| {
            Some(RunCard {
                variant,
                card: repetition::replay(answers)?,
            })
        })
        .collect();
    cards.sort_by(|a, b| a.card.due.total_cmp(&b.card.due));
    Ok(cards)
}

/// Forget the local scores of one kind, or of all of them.
pub fn clear_runs(db: &Connection, kind: Option<RunKind>) -> Result<()> {
    match kind {
        Some(kind) => db.execute("DELETE FROM runs WHERE kind = ?1", params![kind.as_str()]),
        None => db.execute("DELETE FROM runs", []),
    }
    .map(|_| ())
    .sql()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_host::TestHost;
    use serde_json::json;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::store::migrations::migrate(&db).unwrap();
        db
    }

    /// A run as the game sends it; the variant and detail may be left out here.
    fn save(db: &Connection, host: &TestHost, mut sent: Value) -> Value {
        sent.as_object_mut()
            .unwrap()
            .entry("variant")
            .or_insert(json!(""));
        sent.as_object_mut()
            .unwrap()
            .entry("detail")
            .or_insert(json!({}));
        let run: RunInput = serde_json::from_value(sent).unwrap();
        serde_json::to_value(save_run(host, db, &run).unwrap()).unwrap()
    }

    fn summary(db: &Connection, host: &TestHost, kind: RunKind) -> Value {
        serde_json::to_value(run_summary(host, db, kind).unwrap()).unwrap()
    }

    /// A run's row as earlier builds wrote it: the detail in the order sent, whole numbers
    /// without a fraction.
    #[test]
    fn a_saved_run_is_stored_as_before() {
        let db = database();
        let host = TestHost::default();
        save(
            &db,
            &host,
            json!({ "kind": "storm", "variant": "3min", "score": 21,
                    "detail": { "moves": 30, "accuracy": 87.5, "combo": 4, "hard": true } }),
        );
        let row: (String, String, f64, String) = db
            .query_row("SELECT kind, variant, score, detail FROM runs", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap();
        assert_eq!(
            row,
            (
                "storm".into(),
                "3min".into(),
                21.0,
                r#"{"moves":30,"accuracy":87.5,"combo":4,"hard":true}"#.into()
            )
        );
        assert_eq!(
            summary(&db, &host, RunKind::Storm)["recent"][0]["detail"],
            json!({ "moves": 30, "accuracy": 87.5, "combo": 4, "hard": true })
        );
    }
}
