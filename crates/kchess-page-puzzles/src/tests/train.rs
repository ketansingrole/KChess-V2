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

/// A puzzle comes from Lichess and is on the board; the right move solves it, nothing is sent
/// to Lichess without an account, and the attempt is logged and counted as the next replaces it.
#[gpui_kit::test]
fn a_puzzle_comes_and_the_right_move_solves_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));
    assert!(page.shows("chess-board"));
    assert!(page.shows_label("Find the best move for white"));
    assert_eq!(
        args::<calls::PuzzleNext>(&page)[0],
        json!({ "account": "", "angle": "mix", "difficulty": "normal" })
    );
    assert!(page.enabled("puzzle-hint"));

    page.play("h5f7");
    assert!(page.shows_label("Puzzle solved"));
    // Over: the analysis board in place of Hint and Solution, and the puzzle's themes.
    assert!(!page.shows("puzzle-hint"));
    assert!(page.shows("puzzle-analyse"));
    assert!(page.shows_label("Train Mate in 1"));
    assert_eq!(page.script.count::<calls::PuzzleSolve>(), 0);
    page.click("puzzle-next");
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
    let logged = page.logged();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0]["puzzle"]["id"], "Puz01");
    assert_eq!(
        (&logged[0]["win"], &logged[0]["found"], &logged[0]["total"]),
        (&json!(true), &json!(1), &json!(1))
    );
    let solved = page.read(|page| page.session.state().session.solved);
    assert_eq!(solved, 1.);
}

/// A wrong move is said and taken back, and the puzzle goes on: solved after it, it is not
/// counted as solved, and the wrong move is logged with the attempt.
#[gpui_kit::test]
fn a_wrong_move_is_taken_back_and_the_puzzle_goes_on(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![two_movers("Puz01"), mate_in_one("Puz02")]);
    });
    page.play("d2d4");
    assert!(page.shows_label("That’s not the move — try again"));
    page.play("e2e4");
    assert!(page.shows_label("Good move…"));
    page.wait(REPLY);
    page.play("g1f3");
    assert!(page.shows_label("Solved after a mistake — not counted"));
    page.click("puzzle-next");
    let logged = page.logged();
    assert_eq!(logged.len(), 1);
    assert_eq!(
        (&logged[0]["win"], &logged[0]["found"], &logged[0]["wrong"]),
        (&json!(false), &json!(1), &json!(1))
    );
    assert_eq!(
        logged[0]["wrongMoves"],
        json!([{ "index": 0, "uci": "d2d4" }])
    );
}

/// A hint lights up the piece to move; pressed again it hides. Solved with it, the attempt is
/// logged as hinted.
#[gpui_kit::test]
fn a_hint_shows_the_piece_and_is_logged(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    let board = page.read(PuzzlesPage::board);
    let hinted = |page: &mut Page| page.read_with(|_, cx| board.read(cx).hinted());
    page.click("puzzle-hint");
    assert!(hinted(&mut page));
    page.click("puzzle-hint");
    assert!(!hinted(&mut page));
    page.click("puzzle-hint");
    page.play("h5f7");
    page.click("puzzle-next");
    let logged = page.logged();
    assert_eq!(
        (&logged[0]["win"], &logged[0]["hinted"]),
        (&json!(true), &json!(true))
    );
}

/// Solution plays the rest of the puzzle out; it counts as revealed, and Next goes on.
#[gpui_kit::test]
fn the_solution_plays_itself_out(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![two_movers("Puz01"), mate_in_one("Puz02")]);
    });
    page.click("puzzle-solution");
    assert!(page.shows_label("Solution shown — not counted as solved"));
    page.wait(SOLUTION);
    page.wait(SOLUTION);
    let board = page.read(PuzzlesPage::board);
    assert!(page.read_with(|_, cx| board.read(cx).over()));
    page.click("puzzle-next");
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
    assert_eq!(page.logged()[0]["revealed"], true);
    let revealed = page.read(|page| page.session.state().session.revealed);
    assert_eq!(revealed, 1.);
}

/// Once a puzzle is over, the arrows step back through its moves and Return goes on to the
/// next; before, Return does nothing.
#[gpui_kit::test]
fn return_goes_on_and_the_arrows_step_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![two_movers("Puz01"), mate_in_one("Puz02")]);
    });
    page.update(|page, window, cx| window.focus(&page.focus, cx));
    page.press("enter");
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));
    page.play("e2e4");
    page.wait(REPLY);
    page.play("g1f3");
    page.update(|page, window, cx| window.focus(&page.focus, cx));
    let viewing = |page: &mut Page| page.read_with(|page, cx| page.viewing(cx));
    page.press("left");
    assert_eq!(viewing(&mut page), Some(2));
    page.press("home");
    assert_eq!(viewing(&mut page), Some(0));
    page.press("end");
    assert_eq!(viewing(&mut page), None);
    page.press("enter");
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
}

/// With Next after a solve switched on, a solved puzzle gives way to the next after a pause.
#[gpui_kit::test]
fn a_solved_puzzle_goes_on_by_itself_when_asked(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    page.in_window(|_, cx| {
        kchess_ui_app::settings::change(cx, |settings| settings.frontend.puzzle_auto_next = true)
    });
    page.play("h5f7");
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));
    page.wait(crate::AUTO_NEXT_DELAY);
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
}

/// Flip turns the board; the page's actions, which Quick Pick offers, follow the puzzle.
#[gpui_kit::test]
fn the_actions_follow_the_puzzle(cx: &mut gpui_kit::TestAppContext) {
    use crate::Action;
    use kchess_ui_nav::page::PageView as _;
    let mut page = practice(cx);
    let actions = |page: &mut Page| page.read_with(|page, cx| page.actions(cx));
    assert_eq!(
        actions(&mut page),
        [
            Action::Hint,
            Action::Solution,
            Action::Flip,
            Action::CopyFen,
            Action::Next
        ]
    );
    let board = page.read(PuzzlesPage::board);
    let orientation = |page: &mut Page| page.read_with(|_, cx| board.read(cx).orientation());
    page.click("puzzle-flip");
    assert_eq!(orientation(&mut page), shakmaty::Color::Black);
    page.on_page(|page, _, cx| page.act(Action::Flip, cx));
    assert_eq!(orientation(&mut page), shakmaty::Color::White);
    page.on_page(|page, _, cx| page.act(Action::Hint, cx));
    assert!(page.read_with(|_, cx| board.read(cx).hinted()));
    page.on_page(|page, _, cx| page.act(Action::Solution, cx));
    page.wait(SOLUTION);
    assert_eq!(
        actions(&mut page),
        [Action::Flip, Action::CopyFen, Action::Analyse, Action::Next]
    );
    // An action no longer offered does nothing: the hint stays as it was.
    page.on_page(|page, _, cx| page.act(Action::Hint, cx));
    assert!(page.read_with(|_, cx| board.read(cx).hinted()));
    page.on_page(|page, _, cx| page.act(Action::Next, cx));
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
}

/// Lichess fails: the board makes way for the failure, and Try again asks again.
#[gpui_kit::test]
fn a_failed_draw_offers_a_retry(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        core.fail::<calls::PuzzleNext>("Lichess is unreachable");
    });
    assert_eq!(page.phase(), Phase::Error);
    assert!(!page.shows("chess-board"));
    assert!(page.shows("error-offline"));
    page.click("try-again");
    assert_eq!(page.script.count::<calls::PuzzleNext>(), 2);
    page.script
        .answer::<calls::PuzzleNext>(drawn(mate_in_one("Puz01")));
    page.click("try-again");
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));
}

/// Downloaded puzzles without the database: its card stands in for the board; once it is
/// downloaded, a puzzle comes from it, in the rating band the difficulty asks.
#[gpui_kit::test]
fn downloaded_puzzles_wait_for_the_database(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        core.fail::<calls::PuzzleNext>("Lichess is unreachable")
            .answer::<calls::FreeSpace>(Some(1 << 40))
            .answer::<calls::PuzzleDbInstall>(database(true));
        no_database(core);
    });
    page.click("error-offline");
    assert_eq!(page.phase(), Phase::NoDatabase);
    assert_eq!(page.mode(), PuzzleTrainMode::Offline);
    assert_eq!(page.selected(("puzzle-mode", 1usize)), Some(true));
    assert!(page.shows("db-install"));
    assert!(!page.shows("error-offline"));
    page.script
        .answer::<calls::LocalPuzzles>(vec![mate_in_one("Local01")]);
    page.click("db-install");
    assert_eq!(page.script.count::<calls::PuzzleDbInstall>(), 1);
    assert_eq!(page.on_board().as_deref(), Some("Local01"));
    assert_eq!(
        args::<calls::LocalPuzzles>(&page).last(),
        Some(&json!({ "theme": "mix", "minRating": 1350, "maxRating": 1650, "count": 1 }))
    );
}

/// No puzzles left: easier ones, the healthy mix and the downloaded puzzles are offered.
#[gpui_kit::test]
fn no_more_puzzles_offers_easier_ones(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        core.answer::<calls::PuzzleNext>(Reply::Done(PuzzleDraw {
            puzzle: None,
            glicko: None,
        }));
    });
    assert_eq!(page.phase(), Phase::Exhausted);
    assert_eq!(page.label("try-easier").as_deref(), Some("Try Easier"));
    assert!(!page.shows("try-mix"));
    page.click("try-easier");
    let difficulty = page.read_with(|_, cx| crate::difficulty(cx));
    assert_eq!(difficulty, PuzzleDifficulty::Easier);
    assert_eq!(
        args::<calls::PuzzleNext>(&page)
            .last()
            .map(|draw| draw["difficulty"].clone()),
        Some(json!("easier"))
    );
    // Another theme: the healthy mix is offered too.
    page.on_page(|page, window, cx| page.choose_angle("fork", window, cx));
    assert_eq!(page.label("try-easier").as_deref(), Some("Try Easiest"));
    page.click("try-mix");
    let angle = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_angle.clone());
    assert_eq!(angle.as_deref(), Some("mix"));
    page.script
        .answer::<calls::LocalPuzzles>(vec![mate_in_one("Local01")]);
    page.click("try-offline");
    assert_eq!(page.mode(), PuzzleTrainMode::Offline);
    assert_eq!(page.on_board().as_deref(), Some("Local01"));
}

/// Rated puzzles with no account ask for one, and offer to practise instead.
#[gpui_kit::test]
fn rated_puzzles_ask_for_an_account(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    page.click(("puzzle-mode", 2usize));
    assert_eq!(page.phase(), Phase::NoAccount);
    assert!(page.shows("connect-lichess"));
    page.click("other-mode");
    assert_eq!(page.phase(), Phase::Ready);
    assert_eq!(page.mode(), PuzzleTrainMode::Practice);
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

/// Lichess wants the account reconnected: practice goes on without it, rated puzzles say so.
#[gpui_kit::test]
fn a_login_without_the_puzzle_permission_asks_to_reconnect(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        core.answer::<calls::LoadData>(data(&["alice"]))
            .on::<calls::PuzzleNext>(|call| {
                Ok(if call.request.account.is_empty() {
                    drawn(mate_in_one("anonymous"))
                } else {
                    Reply::NeedsReconnect
                })
            });
    });
    assert_eq!(page.on_board().as_deref(), Some("anonymous"));
    page.click(("puzzle-mode", 2usize));
    assert_eq!(page.phase(), Phase::Reconnect);
    assert_eq!(
        page.label("reconnect-lichess").as_deref(),
        Some("Reconnect")
    );
}

/// With ChatGPT connected, the coach nudges while solving (the solve then is not counted), says
/// why a wrong move fails, and explains the solution once the puzzle is over; on a rated puzzle
/// it says nothing until the puzzle is over.
#[gpui_kit::test]
fn the_coach_helps_unless_the_puzzle_is_rated(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::{AiConnection, AiExplanation};
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![two_movers("Puz01"), mate_in_one("Puz02")]);
        core.answer::<calls::AiStatus>(AiConnection {
            connected: true,
            ..AiConnection::default()
        })
        .answer::<calls::AiExplain>(AiExplanation::Told {
            text: "Develop with tempo.".into(),
        })
        .answer::<calls::LoadData>(data(&["alice"]))
        .answer::<calls::PuzzleSolve>(Reply::Done(PuzzleSolveResult { rating_diff: None }));
    });
    page.click("puzzle-nudge-explain");
    let asked = args::<calls::AiExplain>(&page);
    assert_eq!(asked[0]["kind"], "nudge");
    page.play("d2d4");
    page.click("puzzle-wrong-explain");
    let asked = args::<calls::AiExplain>(&page);
    assert_eq!(
        (&asked[1]["kind"], &asked[1]["played"]),
        (&json!("wrong"), &json!("d2d4"))
    );
    page.play("e2e4");
    page.wait(REPLY);
    page.play("g1f3");
    assert!(page.shows_label("Solved with a nudge — not counted"));
    page.click("puzzle-why-explain");
    assert_eq!(args::<calls::AiExplain>(&page)[2]["kind"], "solution");

    // Rated: no coach until the puzzle is over.
    page.click(("puzzle-mode", 2usize));
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
    assert!(!page.shows("puzzle-nudge-explain"));
    page.play("h5f7");
    assert!(page.shows("puzzle-why-explain"));
}
