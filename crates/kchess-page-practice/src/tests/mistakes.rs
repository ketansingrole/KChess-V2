//! Your mistakes: the overview with nothing saved, then with positions due and the games they
//! come from; a due position solved on the board, with a hint, scheduled again by the core; a
//! wrong answer; and a load that fails.

use kchess_contracts::calls;
use kchess_contracts::types::{Account, AppData, Drill, MistakeGame};
use kchess_ui_board::testing::{Opened, RecordingBoard};
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

use super::{Practice, open};
use crate::Tab;
use crate::mistakes::MistakeAction;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// A position of game `game`, due at `due` (0: long ago), whose answer is e4.
fn drill(game: &str, index: u32, due: i64) -> Drill {
    serde_json::from_value(json!({
        "id": format!("{game}:{index}"), "fen": START, "solution": ["e2e4"],
        "judgment": "mistake", "dueAt": due, "streak": 0, "attempts": 0,
    }))
    .expect("a drill")
}

fn game(key: &str, opponent: &str) -> MistakeGame {
    serde_json::from_value(json!({
        "key": key, "fen": START, "moves": [], "white": "You", "black": opponent,
        "player": "white", "playedAt": 1_700_000_000_000_i64,
    }))
    .expect("a game")
}

fn app_data() -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core,
        accounts: vec![Account {
            username: "alice".into(),
            connected: true,
            last_synced_at: None,
            synced_play_time: None,
            game_alerts: true,
        }],
        game_count: 0,
    }
}

/// Far in the future: not due.
const LATER: i64 = 4_000_000_000_000;

/// Your mistakes over a core that keeps `drills` from `games`, answering each one by putting it
/// off.
fn mistakes(
    cx: &mut gpui_kit::TestAppContext,
    drills: Vec<Drill>,
    games: Vec<MistakeGame>,
) -> Practice {
    let answered = drills.clone();
    let mut page = open(cx, Tab::Mistakes, move |script| {
        script
            .answer::<calls::Mistakes>(drills)
            .answer::<calls::MistakeGames>(games)
            .answer::<calls::LoadData>(app_data())
            .on::<calls::AnswerMistake>(move |_| {
                Ok(answered
                    .iter()
                    .map(|drill| Drill {
                        due_at: LATER.into(),
                        ..drill.clone()
                    })
                    .collect())
            });
    });
    page.settle();
    page
}

impl Practice {
    fn mistake_actions(&mut self) -> Vec<crate::Action> {
        self.read_with(|page, cx| page.actions(cx))
    }
}

/// A due position goes on the board; a hint shows which piece moves; the right move solves it and
/// the core schedules it again, leaving nothing due. Review early brings back one not due.
#[gpui_kit::test]
fn a_due_position_is_solved_and_scheduled_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = mistakes(
        cx,
        vec![drill("g0", 1, 0), drill("g0", 2, LATER)],
        vec![game("g0", "Rival")],
    );
    page.click("practice-due");
    assert!(page.shows("mistakes-panel"));
    let current = page.read_with(|page, cx| {
        page.mistakes()
            .and_then(|mistakes| mistakes.read(cx).current().map(|drill| drill.id.clone()))
    });
    assert_eq!(current.as_deref(), Some("g0:1"));
    assert_eq!(
        page.mistake_actions(),
        [
            crate::Action::Mistakes(MistakeAction::Hint),
            crate::Action::Mistakes(MistakeAction::Solution),
            crate::Action::Mistakes(MistakeAction::Flip),
            crate::Action::Mistakes(MistakeAction::Early),
        ],
        "the only due position is on the board: Next has nowhere to go"
    );
    page.click("mistake-hint");
    page.drag_square("e2", "e4", true);
    let answered = page.script.calls::<calls::AnswerMistake>();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0][0], "g0:1");
    assert!(!page.shows("mistake-hint"), "the position is done");
    assert!(!page.enabled("mistake-next"), "nothing due");

    page.click("mistake-early");
    let current = page.read_with(|page, cx| {
        page.mistakes()
            .and_then(|mistakes| mistakes.read(cx).current().map(|drill| drill.id.clone()))
    });
    assert!(current.is_some(), "a position reviewed early");
    assert!(page.shows("mistake-hint"));
}

