//! The board-vision drills: Square colours, Coordinates, Knight paths and Visualise, each started,
//! answered right and wrong by click, key and typing, ended, and its score saved.

use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{RunKind, RunSummary};
use kchess_domain::training::board_vision::{knight_moves, square_color};
use serde_json::{Value, json};

use super::{Practice, open};
use crate::Tab;
use crate::run::Drill as _;
use crate::visualise::Expected;

impl Practice {
    /// The run saved last: its variant, score and detail.
    fn saved(&self) -> Value {
        let saved = self.script.calls::<calls::SaveRun>();
        saved.last().expect("a run saved")[0].clone()
    }

    fn run_score(&mut self) -> String {
        self.label("run-score").expect("the run's score")
    }

    /// The banner's title and detail.
    fn result(&mut self) -> (String, String) {
        self.drawn(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            let banner = window.find("status-banner");
            (
                banner.label().unwrap_or_default().to_string(),
                banner.description().unwrap_or_default().to_string(),
            )
        })
    }
}

/// Each side's recent runs of a mode, so the averages show between runs.
fn coordinate_runs() -> RunSummary {
    serde_json::from_value(json!({
        "kind": "coordinates", "best": { "find": { "score": 12, "playedAt": 0 } },
        "recent": [
            { "id": 3, "kind": "coordinates", "variant": "find", "score": 10, "playedAt": 2,
              "detail": { "side": "white" } },
            { "id": 2, "kind": "coordinates", "variant": "find", "score": 8, "playedAt": 1,
              "detail": { "side": "white" } },
            { "id": 1, "kind": "coordinates", "variant": "find", "score": 6, "playedAt": 0,
              "detail": { "side": "black" } },
        ],
        "total": 3,
    }))
    .expect("the runs")
}

impl Practice {
    fn coordinates_target(&mut self) -> String {
        let drill = self.read(|page| page.coordinates()).expect("the drill");
        self.read_with(|_, cx| drill.read(cx).target_for_test().to_string())
    }
}

impl Practice {
    fn knight_squares(&mut self) -> (String, String) {
        let drill = self.read(|page| page.knight()).expect("the drill");
        self.read_with(|_, cx| {
            let drill = drill.read(cx);
            (
                drill.knight_for_test().to_string(),
                drill.goal_for_test().to_string(),
            )
        })
    }
}

/// The shortest knight path from `from` to `to`.
fn shortest_path(from: &str, to: &str) -> Vec<String> {
    let mut paths = vec![vec![from.to_string()]];
    loop {
        if let Some(path) = paths
            .iter()
            .find(|path| path.last().map(String::as_str) == Some(to))
        {
            return path[1..].to_vec();
        }
        paths = paths
            .iter()
            .flat_map(|path| {
                let last = path.last().expect("a square").clone();
                knight_moves(&last).into_iter().map(move |next| {
                    let mut longer = path.clone();
                    longer.push(next);
                    longer
                })
            })
            .collect();
    }
}

impl Practice {
    fn visualise_expected(&mut self) -> Expected {
        let drill = self.read(|page| page.visualise()).expect("the drill");
        self.read_with(|_, cx| drill.read(cx).expected_for_test())
            .expect("a round")
    }

    /// Answer the round on screen, right or wrong.
    fn visualise_answer(&mut self, right: bool) {
        match self.visualise_expected() {
            // A right choice by its number key, a wrong one by its button.
            Expected::Choice {
                right: index,
                count,
            } if right => {
                assert!(count >= 2, "{count} choices");
                self.press(&(index + 1).to_string());
            }
            Expected::Choice {
                right: index,
                count,
            } => {
                self.click(("visualise-choice", (index + 1) % count));
            }
            Expected::Square(square) => {
                let wrong = if square == "a1" { "h8" } else { "a1" };
                self.click_square(if right { &square } else { wrong }, true);
            }
        }
    }
}

