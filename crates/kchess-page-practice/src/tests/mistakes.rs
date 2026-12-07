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

/// With nothing saved, the overview says so and offers a game to review.
#[gpui_kit::test]
fn with_no_mistakes_a_game_is_offered_to_review(cx: &mut gpui_kit::TestAppContext) {
    let mut page = mistakes(cx, Vec::new(), Vec::new());
    assert!(page.shows("review-a-game"));
    assert!(!page.shows("practice-due"));
    assert!(page.mistake_actions().is_empty());
    page.click("review-a-game");
    assert_eq!(page.opened(), ["History"]);
}

/// The overview counts what is due, lists the games (eight, then all of them) with Insights for
/// an account, and a game's Practice opens it on the analysis board.
#[gpui_kit::test]
fn the_overview_lists_what_is_due_and_the_games(cx: &mut gpui_kit::TestAppContext) {
    let games: Vec<MistakeGame> = (0..10)
        .map(|index| game(&format!("g{index}"), &format!("Rival {index}")))
        .collect();
    let mut page = mistakes(
        cx,
        vec![
            drill("g0", 1, 0),
            drill("g0", 2, LATER),
            drill("g1", 1, LATER),
        ],
        games,
    );
    let board = page.in_window(|_, cx| RecordingBoard::install(cx));
    assert!(page.enabled("practice-due"));
    assert_eq!(
        page.mistake_actions(),
        [
            crate::Action::Mistakes(MistakeAction::Due),
            crate::Action::Mistakes(MistakeAction::Early),
        ]
    );
    assert!(page.shows("practise-game-7"));
    assert!(!page.shows("practise-game-8"), "eight at first");
    page.click("mistakes-all-games");
    assert!(page.shows("practise-game-9"));
    let label = page.label("practise-game-0").unwrap_or_default();
    assert!(label.starts_with("Practice vs Rival 0, "), "{label}");

    page.click("practise-game-0");
    assert_eq!(
        *board.opened(),
        [Opened::Practise {
            game: "g0".into(),
            items: 3,
        }]
    );
    page.click("mistakes-insights");
    assert_eq!(page.opened(), ["Insights"]);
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

/// A wrong move answers the position wrong; Flip, from the page's actions, turns the board.
#[gpui_kit::test]
fn a_wrong_move_is_answered_wrong(cx: &mut gpui_kit::TestAppContext) {
    let mut page = mistakes(cx, vec![drill("g0", 1, 0)], vec![game("g0", "Rival")]);
    page.click("practice-due");
    page.drag_square("d2", "d4", true);
    let answered = page.script.calls::<calls::AnswerMistake>();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0][1], false, "answered wrong");

    let orientation = |page: &mut Practice| {
        page.read_with(|page, cx| {
            let mistakes = page.mistakes().expect("the trainer");
            let board = mistakes.read(cx).board().clone();
            board.read(cx).orientation()
        })
    };
    assert_eq!(orientation(&mut page), shakmaty::Color::White);
    let practice = page.page.clone();
    page.in_window(move |window, cx| {
        <crate::PracticePage as kchess_ui_nav::page::PageView>::act(
            &practice,
            crate::Action::Mistakes(MistakeAction::Flip),
            window,
            cx,
        )
    });
    assert_eq!(orientation(&mut page), shakmaty::Color::Black);
}

/// A load that fails is logged, and nothing is said to be missing.
#[gpui_kit::test]
fn a_load_that_fails_is_logged(cx: &mut gpui_kit::TestAppContext) {
    let before = kchess_ui_app::tests::logged_in("mistake-trainer");
    let mut page = open(cx, Tab::Mistakes, |script| {
        script
            .fail::<calls::Mistakes>("the library could not be read")
            .answer::<calls::MistakeGames>(Vec::new())
            .answer::<calls::LoadData>(app_data());
    });
    page.settle();
    assert!(kchess_ui_app::tests::logged_in("mistake-trainer") > before);
    assert!(!page.shows("practice-due"));
}
