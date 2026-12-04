//! Timed runs as the core keeps them (Puzzle Rush, the practice trainers): a run to save, and the
//! best score saved.

use kchess_contracts::types::{Keyed, RunInput, RunKind, RunRecord, RunSummary};

/// The best score of a variant in a summary.
pub fn best(summary: Option<&RunSummary>, variant: &str) -> Option<f64> {
    Some(summary?.best.get(variant)?.score)
}

/// One of the numbers, words and flags shown with a run's score.
pub use kchess_contracts::types::RunDetailValue as Detail;

/// A finished run of `kind` to save, with its detail (each value a number, word or flag: `87.5`,
/// `"white"`, `true`, converted with `.into()`) in the order it is shown.
pub fn input<const N: usize>(
    kind: RunKind,
    variant: impl Into<String>,
    score: f64,
    detail: [(&str, Detail); N],
) -> RunInput {
    RunInput {
        kind,
        variant: variant.into(),
        score,
        detail: Keyed(
            detail
                .into_iter()
                // A number that is not one (NaN) is left out: the core refuses it.
                .filter(|(_, value)| value.as_f64().is_none_or(f64::is_finite))
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
        ),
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
            serde_json::to_value(&run.detail).expect("the detail as JSON"),
            json!({ "mistakes": 2, "accuracy": 87.5, "side": "white", "success": true })
        );
        let keys: Vec<&str> = run.detail.iter().map(|(key, _)| key).collect();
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
