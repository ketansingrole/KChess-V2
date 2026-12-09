//! The Train tab: a puzzle loaded and played right, wrong, with a hint or its solution shown,
//! the next one, the modes and choices, and what stands in for the board when no puzzle comes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{
    Puzzle, PuzzleDifficulty, PuzzleDraw, PuzzleSolveResult, PuzzleTrainMode, Reply,
};
use kchess_contracts::{CoreError, ErrorKind};
use kchess_ui_app::scripted::Script;
use serde_json::{Value, json};

use super::{Page, Tab, args, data, database, drawn, mate_in_one, open, two_movers};
use crate::{Phase, PuzzlesPage};

/// A move takes this long to be answered on the board, and a step of the solution to play.
const REPLY: Duration = Duration::from_millis(400);
const SOLUTION: Duration = Duration::from_secs(2);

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

/// The database is missing: Downloaded mode asks for it.
pub(super) fn no_database(core: &Script) {
    core.on::<calls::LocalPuzzles>(|_| {
        Err(CoreError::new("No puzzle database").with_kind(ErrorKind::NoPuzzleDatabase))
    });
}

fn practice(cx: &mut gpui_kit::TestAppContext) -> Page {
    open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01"), mate_in_one("Puz02")]);
    })
}

impl Page {
    /// The id of the puzzle on the board.
    pub(crate) fn on_board(&mut self) -> Option<String> {
        self.read(PuzzlesPage::current_puzzle)
    }

    pub(crate) fn phase(&mut self) -> Phase {
        self.read(|page| page.session.phase())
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

    fn mode(&mut self) -> PuzzleTrainMode {
        self.read_with(|_, cx| PuzzlesPage::mode(cx))
    }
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

