//! The game review: asked for, found already stored, stopped; its table's counts and its chart
//! taking the board to a move; and practising the game's mistakes on the board, found, missed,
//! hinted, revealed and finished.

use kchess_contracts::calls;
use kchess_contracts::types::{Drill, MistakesAdded};

use super::{Board, open_board, review_of};
use crate::game::STANDARD_FEN;

/// `GAME`'s main line, as `review_of` reviews it.
const PLAYED: &str = "1. e4 e5 2. Nf3 Nc6 *";

fn key() -> String {
    kchess_domain::records::review::review_key(
        STANDARD_FEN,
        &["e2e4", "e7e5", "g1f3", "b8c6"],
        None,
    )
}

/// The board with `PLAYED` on it, whose review the core keeps, the Review tool shown.
fn reviewed(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::ReviewGet>(Some(review_of(key())));
    });
    board.load(PLAYED);
    show_review(&mut board);
    board
}

fn show_review(board: &mut Board) {
    board.in_window(|_, cx| {
        crate::prefs::set(
            cx,
            kchess_ui_nav::page::ViewPreference::AnalysisTool(Some("review".into())),
        )
    });
}

/// White's blunder, 2. Nf3, kept to practise: Bc4 was the move.
fn blunder() -> Drill {
    Drill {
        id: format!("{}:2", key()),
        fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into(),
        solution: vec!["f1c4".into()],
        judgment: "blunder".into(),
        due_at: 0.into(),
        streak: 0.into(),
        attempts: 0.into(),
        variant: None,
        tactic: None,
    }
}

/// A review the core kept is shown as the game opens: each side's labelled moves are counted,
/// and a count pressed goes to that side's next such move.
#[gpui_kit::test]
fn a_stored_review_is_shown_and_its_counts_go_to_the_moves(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    assert!(board.read_with(|page, cx| page.finished_review(cx).is_some()));
    let asked = board.script.calls::<calls::ReviewGet>();
    assert_eq!(
        asked.last().expect("looked up")[1],
        serde_json::json!(["e2e4", "e7e5", "g1f3", "b8c6"])
    );
    let labels = board.labels();
    assert!(
        labels.iter().any(|label| label == "Next Blunders: 1"),
        "{labels:?}"
    );
    assert!(!board.shows("review-start"), "nothing more to review");
    board.click("count-blunder-White");
    assert_eq!(board.san(), "Nf3", "White's blunder");
    // Black made none: its count goes nowhere.
    board.click("count-blunder-Black");
    assert_eq!(board.san(), "Nf3");
}

/// The chart pressed takes the board to the move under the pointer: its middle, the second of
/// four moves.
#[gpui_kit::test]
fn the_chart_takes_the_board_to_a_move(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board.click_label("Evaluation chart");
    assert_eq!(board.san(), "e5");
}

/// Review game asks the core for the main line's review; while another review runs it waits,
/// and Stop takes it out of the queue.
#[gpui_kit::test]
fn a_review_is_asked_for_and_stopped(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |script| {
        script
            .answer::<calls::ReviewRequest>(None)
            .answer::<calls::ReviewCancel>(());
    });
    board.load(PLAYED);
    show_review(&mut board);
    assert_eq!(board.label("review-start").as_deref(), Some("Review game"));
    board.click("review-start");
    let asked = board.script.calls::<calls::ReviewRequest>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0]["fen"], STANDARD_FEN);
    assert!(board.shows("review-stop"), "waiting for another review");
    assert!(!board.shows("review-start"));
    board.click("review-stop");
    let cancelled = board.script.calls::<calls::ReviewCancel>();
    assert_eq!(cancelled, [vec![serde_json::json!(key())]]);
    assert!(board.shows("review-start"), "it can be asked for again");
}

/// An empty board has nothing to review; while a live game holds engine help back the review
/// is held back too, and with Lichess not yet asked whether one is played, Check again asks.
#[gpui_kit::test]
fn the_review_waits_for_moves_and_for_engine_help(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::live_game::Pause;
    let mut board = open_board(cx, Default::default(), |_| {});
    show_review(&mut board);
    assert!(!board.shows("review-start"), "nothing to review");
    board.load(PLAYED);
    assert!(board.shows("review-start"));
    board.pause(Some(Pause::LiveGame));
    assert!(!board.shows("review-start"), "held back");
    assert!(!board.shows("assistance-check-again"));
    board.pause(Some(Pause::Unverified));
    assert!(board.shows("assistance-check-again"));
    board.pause(None);
    assert!(board.shows("review-start"));
}

/// Practice mistakes keeps the side's mistakes for practice and starts on the first: a wrong
/// move is taken back and counts the position as missed; the solution shown plays the best move;
/// Finish scores it, Practice again starts over, and a clean find is answered solved.
#[gpui_kit::test]
fn a_reviews_mistakes_are_practised(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board
        .script
        .answer::<calls::AddMistakes>(MistakesAdded {
            added: 1,
            items: vec![blunder()],
        })
        .answer::<calls::AnswerMistake>(vec![blunder()]);
    board.click("practice-review-mistakes");
    let added = board.script.calls::<calls::AddMistakes>();
    assert_eq!(added.len(), 1, "only White made mistakes: {added:?}");
    assert_eq!(added[0][0], serde_json::json!(key()));
    assert!(board.read(|page| page.practice.is_some()));
    assert_eq!(board.san(), "e5", "the position before the blunder");
    assert!(board.shows("practice-hint"));

    // Regression: the board plays a move the moment it is made, and the page, refusing it,
    // showed the same position again, which left the piece where it was dropped.
    let squares = |board: &mut Board| {
        shakmaty::Square::ALL.map(|square| board.label(("square", usize::from(square))))
    };
    let before = squares(&mut board);
    assert_eq!(
        before[usize::from(shakmaty::Square::D2)].as_deref(),
        Some("d2, white pawn")
    );
    board.drag_square("d2", "d4", true);
    assert_eq!(board.san(), "e5", "a wrong move goes back off the board");
    assert_eq!(
        squares(&mut board),
        before,
        "the piece is back on its square"
    );
    assert!(board.read(|page| {
        page.practice
            .as_ref()
            .is_some_and(|p| p.status == crate::practice::Status::Wrong)
    }));

    board.click("practice-hint");
    let hint = board.read(|page| page.practice_shapes().and_then(|shapes| shapes.hint));
    assert_eq!(hint, Some(shakmaty::Square::F1), "the piece to move");

    board.click("practice-solution");
    assert_eq!(board.san(), "Bc4", "the best move played");
    let answered = board.script.calls::<calls::AnswerMistake>();
    assert_eq!(answered.last().expect("answered")[1], false, "not found");
    assert_eq!(board.label("practice-next").as_deref(), Some("Finish"));
    board.click("practice-next");
    assert!(board.shows("practice-again"));

    board.click("practice-again");
    assert_eq!(board.san(), "e5", "back at the first position");
    board.drag_square("f1", "c4", true);
    assert_eq!(board.san(), "Bc4");
    let answered = board.script.calls::<calls::AnswerMistake>();
    assert_eq!(answered.last().expect("answered")[1], true, "found unaided");
    board.click("practice-next");
    board.click("practice-done");
    assert!(board.read(|page| page.practice.is_none()));
}

/// A review whose side has nothing to keep says so instead of starting practice.
#[gpui_kit::test]
fn a_review_with_nothing_to_practise_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board.script.answer::<calls::AddMistakes>(MistakesAdded {
        added: 0,
        items: Vec::new(),
    });
    board.click("practice-review-mistakes");
    assert!(board.read(|page| page.practice.is_none()));
    assert_eq!(
        board
            .read(|page| page.review.practice_feedback.clone())
            .as_deref(),
        Some("No verified mistakes to practice")
    );
}

/// Skip moves on, and Stop practice gives the board back as it was.
#[gpui_kit::test]
fn practice_is_skipped_and_stopped(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board.script.answer::<calls::AddMistakes>(MistakesAdded {
        added: 1,
        items: vec![blunder()],
    });
    board.click("practice-review-mistakes");
    // Stepping away offers the way back.
    board.click("analysis-start");
    assert!(board.shows("practice-back"));
    board.click("practice-back");
    assert_eq!(board.san(), "e5");
    board.click("practice-skip");
    assert!(board.shows("practice-again"), "the only position skipped");
    board.click("stop-practice");
    assert!(board.read(|page| page.practice.is_none()));
}
