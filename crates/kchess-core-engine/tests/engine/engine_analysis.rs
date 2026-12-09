//! Analysis through the scripted engine: streamed
//! lines, MultiPV, the repetition context, superseded requests, interrupted and completed output,
//! and the payload shape of `engine:analysis`.

use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_core_engine::engine::analysis::{Analysis, AnalysisSink, AnalysisUpdate, Reason};
use kchess_domain::replay::replay_positions;
use serde_json::json;
use support::{context, fake_path, log_path, received, scheduler, wait_until};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const ITALIAN: &str = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
/// White mates in one with Ra8#.
const MATE_IN_ONE: &str = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";
const WAIT: Duration = Duration::from_secs(20);

type Updates = Arc<Mutex<Vec<AnalysisUpdate>>>;

fn recorder() -> (Updates, AnalysisSink) {
    let updates: Updates = Arc::new(Mutex::new(Vec::new()));
    let sink_updates = Arc::clone(&updates);
    let sink: AnalysisSink = Arc::new(move |update| {
        sink_updates.lock().expect("updates").push(update);
    });
    (updates, sink)
}

fn find(updates: &Updates, test: impl Fn(&AnalysisUpdate) -> bool) -> Option<AnalysisUpdate> {
    updates
        .lock()
        .expect("updates")
        .iter()
        .find(|update| test(update))
        .cloned()
}

fn analysis_with(mode: &str, log: &std::path::Path) -> (Analysis, Arc<support::Recording>) {
    let host = support::host();
    let ctx = context(&host, scheduler(4, false), mode, log);
    (Analysis::new(ctx), host)
}

#[tokio::test]
async fn requests_that_are_not_positions_are_refused() {
    let log = log_path("analysis-refused");
    let (analysis, _) = analysis_with("search", &log);
    let (_updates, sink) = recorder();
    assert!(
        analysis
            .start_analysis(json!({ "fen": "startpos", "lines": 1 }), &fake_path(), sink)
            .is_err()
    );
    assert!(!analysis.analysis_running());
}

/// A drop that is no legal move there, or a variant KChess does not know, is refused.
#[tokio::test]
async fn a_variant_request_is_checked_under_its_rules() {
    let log = log_path("analysis-variant-invalid");
    let (analysis, _) = analysis_with("search", &log);
    let (_, sink) = recorder();
    let root = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
    for request in [
        json!({ "fen": root, "rootFen": root, "moves": ["P@e4"], "lines": 1, "variant": "crazyhouse" }),
        json!({ "fen": root, "lines": 1, "variant": "shogi" }),
    ] {
        assert!(
            analysis
                .start_analysis(request.clone(), &fake_path(), Arc::clone(&sink))
                .is_err(),
            "{request}"
        );
    }
}
