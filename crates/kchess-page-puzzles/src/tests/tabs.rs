//! The Daily, History and Lichess stats tabs: the puzzle of the day and a linked puzzle, every
//! attempt with its filters and actions, and the account's numbers from Lichess.

use kchess_contracts::calls;
use kchess_contracts::types::{
    PuzzleActivityEntry, PuzzleAttempt, PuzzleDashboard, PuzzleProgress, PuzzleTrainMode, Reply,
};
use kchess_ui_nav::page::{PageTab as _, PageView as _};
use serde_json::json;

use super::train::deal;
use super::{Board, Page, Tab, args, data, mate_in_one, open};
use crate::{Action, PuzzlesPage};

/// An attempt logged here: `outcome` in `mode`, of the puzzle `id`, `at` ms after the epoch.
fn attempt(id: &str, mode: &str, outcome: &str, at: i64) -> PuzzleAttempt {
    serde_json::from_value(json!({
        "id": at, "at": at, "day": "2026-12-01", "puzzle": mate_in_one(id), "mode": mode,
        "retry": false, "outcome": outcome, "hinted": false, "found": 1, "total": 1,
        "wrong": u32::from(outcome != "solved"),
    }))
    .expect("an attempt")
}

impl Page {
    fn tab(&mut self) -> Tab {
        self.read_with(|_, cx| Tab::stored(cx))
    }

    fn choose(&mut self, tab: Tab) {
        self.in_window(|_, cx| tab.store(cx));
    }
}

