//! Timed runs as the core keeps them (Puzzle Rush, the practice trainers): a run to save, and the
//! best score saved.

use kchess_contracts::types::{RunInput, RunKind, RunRecord, RunSummary};

/// The best score of a variant in a summary.
pub fn best(summary: Option<&RunSummary>, variant: &str) -> Option<f64> {
    Some(summary?.best.get(variant)?.score)
}

/// One of the numbers, words and flags shown with a run's score.
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    Number(f64),
    Whole(u64),
    Text(String),
    Flag(bool),
}

impl From<f64> for Detail {
    fn from(number: f64) -> Detail {
        Detail::Number(number)
    }
}

impl From<u32> for Detail {
    fn from(number: u32) -> Detail {
        Detail::Whole(u64::from(number))
    }
}

impl From<usize> for Detail {
    fn from(number: usize) -> Detail {
        Detail::Whole(number as u64)
    }
}

impl From<bool> for Detail {
    fn from(flag: bool) -> Detail {
        Detail::Flag(flag)
    }
}

impl From<&str> for Detail {
    fn from(text: &str) -> Detail {
        Detail::Text(text.to_string())
    }
}

impl From<String> for Detail {
    fn from(text: String) -> Detail {
        Detail::Text(text)
    }
}

/// A finished run of `kind` to save, with its detail in the order it is shown.
#[expect(
    clippy::disallowed_types,
    reason = "RunInput's detail is still JSON in the contracts; this is the one place it is built"
)]
pub fn input<const N: usize>(
    kind: RunKind,
    variant: impl Into<String>,
    score: f64,
    detail: [(&str, Detail); N],
) -> RunInput {
    use serde_json::Value;
    RunInput {
        kind,
        variant: variant.into(),
        score,
        detail: detail
            .into_iter()
            .filter_map(|(name, value)| {
                let value = match value {
                    Detail::Number(number) => Value::Number(serde_json::Number::from_f64(number)?),
                    Detail::Whole(number) => Value::Number(number.into()),
                    Detail::Text(text) => Value::String(text),
                    Detail::Flag(flag) => Value::Bool(flag),
                };
                Some((name.to_string(), value))
            })
            .collect(),
    }
}

/// A saved run's number `name` (its accuracy, …).
pub fn number(run: &RunRecord, name: &str) -> Option<f64> {
    run.detail.get(name)?.as_f64()
}

/// A saved run's word `name` (the side played, …).
pub fn text<'a>(run: &'a RunRecord, name: &str) -> Option<&'a str> {
    run.detail.get(name)?.as_str()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A run's detail is kept in order; a number that is not one (NaN) is left out.
    #[test]
    fn a_run_keeps_its_detail_in_order() {
        let run = input(
            RunKind::Rush,
            "standard",
            12.,
            [
                ("mistakes", 2_u32.into()),
                ("accuracy", 87.5.into()),
                ("side", "white".into()),
                ("success", true.into()),
                ("broken", f64::NAN.into()),
            ],
        );
        assert_eq!(run.variant, "standard");
        assert_eq!(run.score, 12.);
        assert_eq!(
            json!(run.detail),
            json!({ "mistakes": 2, "accuracy": 87.5, "side": "white", "success": true })
        );
        let keys: Vec<&String> = run.detail.keys().collect();
        assert_eq!(keys, ["mistakes", "accuracy", "side", "success"]);
    }

    #[test]
    fn a_saved_runs_detail_reads_by_name() {
        let run: RunRecord = serde_json::from_value(json!({
            "id": 1, "kind": "coordinates", "variant": "standard", "score": 20.0, "playedAt": 0,
            "detail": { "accuracy": 90, "side": "black" },
        }))
        .expect("a run");
        assert_eq!(number(&run, "accuracy"), Some(90.));
        assert_eq!(text(&run, "side"), Some("black"));
        assert_eq!(text(&run, "accuracy"), None);
        assert_eq!(number(&run, "gone"), None);
    }

    #[test]
    fn the_best_score_is_the_variants() {
        let summary: RunSummary = serde_json::from_value(json!({
            "kind": "rush",
            "best": { "standard": { "score": 9.0, "playedAt": 0 } },
            "recent": [],
            "total": 1,
        }))
        .expect("a summary");
        assert_eq!(best(Some(&summary), "standard"), Some(9.));
        assert_eq!(best(Some(&summary), "chess960"), None);
        assert_eq!(best(None, "standard"), None);
    }
}
