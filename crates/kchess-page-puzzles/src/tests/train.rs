//! The Train tab: a puzzle loaded and played right, wrong, with a hint or its solution shown,
//! the next one, the modes and choices, and what stands in for the board when no puzzle comes.

use std::sync::{Arc, Mutex};

use kchess_contracts::calls;
use kchess_contracts::types::{Puzzle, PuzzleSolveResult, Reply};
use kchess_ui_app::scripted::Script;
use serde_json::{Value, json};

use super::{Page, Tab, args, data, drawn, mate_in_one, open};
use crate::PuzzlesPage;

/// Lichess hands out `puzzles` in turn, the last again once they run out.
pub(super) fn deal(core: &Script, puzzles: Vec<Puzzle>) {
    let dealt = Arc::new(Mutex::new(0usize));
    core.on::<calls::PuzzleNext>(move |_| {
        let mut dealt = dealt.lock().expect("the count");
        let puzzle = puzzles[(*dealt).min(puzzles.len() - 1)].clone();
        *dealt += 1;
        Ok(drawn(puzzle))
    });
}

/// A rated puzzle is drawn for the account, its result sent as it ends and the rating change
/// shown; a hint makes the next one unrated.
#[gpui_kit::test]
fn a_rated_result_goes_to_lichess_and_its_rating_change_is_shown(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Tab::Train, |core| {
        core.answer::<calls::LoadData>(data(&["alice"]))
            .on::<calls::PuzzleNext>(|_| {
                Ok(Reply::Done(
                    serde_json::from_value(json!({
                        "puzzle": mate_in_one("Puz01"), "glicko": { "rating": 1500.0 },
                    }))
                    .expect("a draw"),
                ))
            })
            .answer::<calls::PuzzleSolve>(Reply::Done(PuzzleSolveResult {
                rating_diff: Some(Some(12)),
            }));
    });
    page.click(("puzzle-mode", 2usize));
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));
    assert_eq!(
        args::<calls::PuzzleNext>(&page)
            .last()
            .map(|draw| draw["account"].clone()),
        Some(json!("alice"))
    );
    page.play("h5f7");
    assert_eq!(
        args::<calls::PuzzleSolve>(&page),
        [json!({ "account": "alice", "angle": "mix", "id": "Puz01", "win": true, "rated": true })]
    );
    assert_eq!(
        page.label("puzzle-rated").as_deref(),
        Some("Lichess puzzle rating +12 → 1512")
    );

    page.click("puzzle-next");
    page.click("puzzle-hint");
    page.play("h5f7");
    let sent = args::<calls::PuzzleSolve>(&page);
    assert_eq!(
        sent.last().map(|solve| solve["rated"].clone()),
        Some(json!(false))
    );
}

impl Page {
    /// The id of the puzzle on the board.
    pub(crate) fn on_board(&mut self) -> Option<String> {
        self.read(PuzzlesPage::current_puzzle)
    }

    /// Play `uci` on the board, White at the bottom, as a pointer would.
    pub(crate) fn play(&mut self, uci: &str) {
        self.click_square(&uci[..2], true);
        self.click_square(&uci[2..4], true);
    }

    /// The attempts logged, as the core read them.
    pub(crate) fn logged(&self) -> Vec<Value> {
        args::<calls::RecordPuzzleAttempt>(self)
    }
}
