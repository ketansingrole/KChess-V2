//! Game review on the analysis board, by the scripted engine: started, finished and kept.

use super::Harness;

const SCHOLARS_MATE: &str = "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0";

/// The analysis board on Scholar's mate, from an import as a person would load it.
fn scholars_mate(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    super::analysis::import(&mut app, SCHOLARS_MATE);
    app.click("Review");
    app
}

/// Wait until the review has run to its end: nothing left to start, nothing left to stop.
fn wait_for_review(app: &mut Harness) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for("the review to finish", |window, _| {
        window.try_find("practice-review-mistakes").is_some()
            && window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
    });
}

#[gpui_kit::test]
fn a_game_is_reviewed_to_its_end(cx: &mut gpui_kit::TestAppContext) {
    let mut app = scholars_mate(cx);
    assert!(!app.shows("practice-review-mistakes"));
    app.click("review-start");
    wait_for_review(&mut app);
}

/// A drill answered twice in quick succession: the first answer's list, arriving last, undid
/// the second answer.
#[gpui_kit::test]
fn an_earlier_drill_answer_does_not_undo_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    use gpui_kit::test::TestWindowExt as _;
    // A blunder the tablebases judge, whose drill has their move to find.
    let mut app = Harness::start_with(cx, super::practice::with_tablebases);
    app.open("Analysis board");
    super::analysis::import(
        &mut app,
        "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/1k6/R3K3 w - - 0 1\"]\n\n1. Ra2+ Kxa2 1/2-1/2",
    );
    app.wait_gone("import-run");
    app.click("Review");
    app.click("review-start");
    app.wait_for("the review to finish", |window, cx| {
        window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
            && crate::shell::view::<AnalysisPage>(cx)
                .is_some_and(|page| page.read(cx).finished_review(cx).is_some())
    });
    let key = app.with_window(|_, cx| {
        crate::shell::view::<AnalysisPage>(cx)
            .expect("the analysis board")
            .read(cx)
            .mainline_key()
    });
    let added = app.request(kchess_contracts::calls::AddMistakes {
        review_key: kchess_contracts::check::ReviewKey(key),
        color: None,
    });
    let drill = added.items.first().cloned().expect("a mistake to practise");
    let drills = |cx: &gpui_kit::App| {
        crate::shell::view::<AnalysisPage>(cx)
            .map(|page| serde_json::to_value(page.read(cx).drills()).expect("drills"))
    };
    let answer = |app: &mut Harness, clean: bool| {
        let drill = drill.clone();
        app.cx.update(|cx| {
            crate::shell::view::<AnalysisPage>(cx)
                .expect("the analysis board")
                .update(cx, |page, cx| page.answer_drill(&drill, clean, cx))
        });
    };
    let before = app.cx.update(|cx| drills(cx));
    let early = app.hold_answers::<kchess_contracts::calls::AnswerMistake>();
    answer(&mut app, false);
    early.stop_holding();
    answer(&mut app, true);
    app.wait_for("the second answer", |_, cx| drills(cx) != before);
    let latest = app.cx.update(|cx| drills(cx));
    early.release();
    app.holds_for_a_while("the second answer", |_, cx| drills(cx) == latest);
}

/// The glyph you give a move is the one the board shows on it, over the review's label; taken off
/// again, the review's is back.
#[gpui_kit::test]
fn your_glyph_on_a_move_is_shown_over_the_reviews(cx: &mut gpui_kit::TestAppContext) {
    let mut app = scholars_mate(cx);
    app.click("review-start");
    wait_for_review(&mut app);
    // The game's last move, Qxf7#.
    app.click("analysis-end");
    // The moves and their glyphs are under Moves; the review opened its own tab.
    app.click("Moves");
    let reviews = app
        .find("board-badge")
        .label()
        .map(str::to_string)
        .expect("the review's label on the move");
    assert_ne!(reviews, "!?");
    app.click("glyph-5");
    app.wait_for("your glyph on the board", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("board-badge")
            .is_some_and(|badge| badge.label() == Some("!?"))
    });
    app.click("glyph-5");
    app.wait_for("the review's label back", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("board-badge")
            .is_some_and(|badge| badge.label() == Some(reviews.as_str()))
    });
}

/// 2026-11-21: the board reopened its game at launch without looking up the game's review, so
/// the kept review showed only when something else looked: the review queue's first report, 10 s
/// after launch. The board finds it before the queue has said anything.
#[gpui_kit::test]
fn a_finished_review_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = scholars_mate(cx);
    app.click("review-start");
    wait_for_review(&mut app);

    let mut app = app.restart();
    app.open("Analysis board");
    wait_for_review(&mut app);
    let reports = app.with_window(|_, cx| {
        let reviews = cx.global::<crate::reviews::ReviewHandle>().0.clone();
        reviews.read(cx).status_events()
    });
    assert_eq!(
        reports, 0,
        "the review showed only after the queue reported"
    );
}

/// 2026-11-20: the board asked for its review while the check for a Lichess game had not
/// answered (refused 39 times in a development log), and never asked again: once the check
/// failed, the review stayed missing until the moves changed.
#[gpui_kit::test]
fn a_review_held_back_by_the_startup_check_shows_once_it_ends(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.wait_for("engine help", |_, cx| {
        crate::online::handle(cx).read(cx).assistance_allowed()
    });
    app.open("Analysis board");
    super::analysis::import(&mut app, SCHOLARS_MATE);
    app.click("Review");
    app.click("review-start");
    wait_for_review(&mut app);

    // The check on the next launch fails: the board's lookup is held back, not refused.
    lichess.lock().fail_check = true;
    let mut app = app.restart();
    app.wait_for("the check to fail", |_, cx| {
        crate::online::handle(cx).read(cx).pause() == Some(crate::online::Pause::Unverified)
    });
    app.open("Analysis board");
    // The review queue reports its status meanwhile (it looks for work 10 s after launch): the
    // board follows the reviews again, and asked for its review then, to be refused.
    app.with_window(|_, cx| {
        let reviews = cx.global::<crate::reviews::ReviewHandle>().0.clone();
        reviews.update(cx, |_, cx| cx.notify());
    });
    app.settle();
    assert!(
        !app.shows("practice-review-mistakes"),
        "held back until Lichess answers"
    );
    lichess.lock().fail_check = false;
    app.click("assistance-check-again");
    wait_for_review(&mut app);
}

/// A Crazyhouse game is reviewed in Crazyhouse, drops and all: the review is asked for in its
/// variant and kept under it, and its mistakes are offered for practice.
#[gpui_kit::test]
fn a_crazyhouse_game_is_reviewed_in_its_variant(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    super::analysis::import(
        &mut app,
        "[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 3. P@e3 *",
    );
    app.wait_gone("import-run");
    app.click("Review");
    app.click("review-start");
    let page = |cx: &gpui_kit::App| crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx);
    app.wait_for("the review to finish", |window, cx| {
        window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
            && page(cx).is_some_and(|page| page.read(cx).finished_review(cx).is_some())
    });
    let (review, analysis) = app
        .with_window(|_, cx| page(cx).and_then(|page| page.read(cx).finished_review(cx)))
        .expect("the finished review");
    assert_eq!(
        review
            .variant
            .as_ref()
            .map(kchess_contracts::types::Named::as_str),
        Some("crazyhouse"),
        "{review:?}"
    );
    assert_eq!(review.moves.len(), 5, "{review:?}");
    // Every move, the drop too, is judged.
    assert_eq!(analysis.moves.len(), 5, "{analysis:?}");
    // Its mistakes may be practised, in Crazyhouse (`store::library` and `e2e::practice` play
    // them; the scripted engine's lines are not legal here, so it makes no drill).
    assert!(app.shows("practice-review-mistakes"));
}

/// With the endgame tablebases on this computer, a review judges five pieces or fewer by them:
/// leaving the rook to be taken in a won KR vs K is the blunder that draws it, whatever the
/// engine would have said.
#[gpui_kit::test]
fn an_endgame_is_reviewed_by_the_tablebases(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start_with(cx, super::practice::with_tablebases);
    app.open("Analysis board");
    super::analysis::import(
        &mut app,
        "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/1k6/R3K3 w - - 0 1\"]\n\n1. Ra2+ Kxa2 1/2-1/2",
    );
    app.wait_gone("import-run");
    app.click("Review");
    app.click("review-start");
    let page = |cx: &gpui_kit::App| crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx);
    app.wait_for("the review to finish", |window, cx| {
        window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
            && page(cx).is_some_and(|page| page.read(cx).finished_review(cx).is_some())
    });
    let (review, analysis) = app
        .with_window(|_, cx| page(cx).and_then(|page| page.read(cx).finished_review(cx)))
        .expect("the finished review");
    let first = review.evals[0].clone().expect("the start's score");
    assert!(first.tablebase, "{first:?}");
    assert_eq!(
        analysis.moves[0].judgment,
        Some(kchess_domain::records::review::Judgment::Blunder),
        "{analysis:?} {review:?}"
    );
    // The move's mark says what it gave away, and the tables' move that kept the win.
    app.click("Moves");
    let path = crate::game::tree::path_of(&["a1a2".to_string()]);
    let said = app
        .find(format!("label-{path}"))
        .label()
        .map(str::to_string)
        .unwrap_or_default();
    assert!(
        said.starts_with("Blunder: throws away the win · R") && said.ends_with(" wins (tablebase)"),
        "{said}"
    );
}

/// A game's mistake opened to practise on the analysis board: 3...Nf6, where 3...g6 holds.
fn open_practice(app: &mut Harness) {
    use kchess_ui_board::analysis::{Open, open};
    let moves = ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"];
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    // The key a review of this game has, which practice keeps to while the game is on the board.
    let key = kchess_domain::records::review::review_key(start, &moves.map(String::from), None);
    // Black to move after 3.Bc4, where 3...Nf6 walked into mate and 3...g6 holds.
    let game = kchess_contracts::types::MistakeGame {
        key: key.clone(),
        fen: start.into(),
        moves: moves.map(String::from).to_vec(),
        white: None,
        black: None,
        player: Some(shakmaty::Color::Black),
        game_id: None,
        account: None,
        played_at: 0.,
    };
    let drill = kchess_domain::library::Drill {
        id: format!("{key}:5"),
        fen: "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3".into(),
        solution: vec!["g7g6".into()],
        judgment: "blunder".into(),
        due_at: 0.into(),
        streak: 0.into(),
        attempts: 0.into(),
        variant: None,
        tactic: None,
    };
    app.with_window(|window, cx| {
        open(
            Open::Practise {
                game,
                items: vec![drill],
            },
            window,
            cx,
        )
    });
}

/// Engine help held back or allowed, as the check for a Lichess game in progress decides: the
/// core reports it (`CoreEvent::Assistance`), so the app's read of it at startup, answered later,
/// cannot put back what it read before. Set on the page's state alone, it was: on macOS
/// (2026-12-06) the startup read answered "allowed" after the test held help back, and practice
/// showed.
fn set_assistance(app: &mut Harness, assistance: kchess_contracts::types::Assistance) {
    use crate::core::{AppCore, ClientEvent, CoreEvent};
    app.with_window(|_, cx| {
        let core = cx.global::<AppCore>().clone();
        core.events.update(cx, |_, cx| {
            cx.emit(ClientEvent::Event(CoreEvent::Assistance(assistance)))
        });
    });
    app.settle();
}

/// Practice opened while engine help is held back (as at startup, while KChess still asks
/// Lichess for a game in progress) waits, hidden, and starts once help is allowed. It started and
/// ended in the same moment and never came back: on a loaded machine the Mistakes page's Practice
/// did nothing (found with `KCHESS_TEST_JITTER`).
#[gpui_kit::test]
fn practice_opened_while_help_is_held_back_starts_once_allowed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.settle();
    set_assistance(&mut app, kchess_contracts::types::Assistance::Unverified);
    open_practice(&mut app);
    app.settle();
    assert!(
        !app.shows("practice-hint"),
        "practice shown while help is held back"
    );
    // Nor does it judge a move: the mistake played again stays on the board as any move would,
    // where practice would take it back as wrong.
    let white_at_bottom = app.white_at_bottom();
    app.drag_square("g8", "f6", white_at_bottom);
    app.settle();
    assert_eq!(app.square_name("f6"), "f6, black knight");
    assert!(!app.shows("practice-solution"));
    // Back at the position, practice shows once help is allowed.
    app.press("left");
    set_assistance(&mut app, kchess_contracts::types::Assistance::Allowed);
    app.wait_for("practice to start", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("practice-hint").is_some()
    });
}

/// A wrong answer while practising a game's mistakes goes back off the board: the board plays a
/// move the moment it is made, and the page, refusing it, showed the same position again, which
/// left the piece where it was dropped.
#[gpui_kit::test]
fn a_wrong_answer_in_practice_goes_back_off_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_practice(&mut app);
    app.wait_for("practice to start", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("practice-hint").is_some()
    });
    let squares = |app: &mut Harness| {
        shakmaty::Square::ALL
            .map(|square| app.square_name(&square.to_string()))
            .to_vec()
    };
    let before = squares(&mut app);
    assert_eq!(app.square_name("g8"), "g8, black knight", "{before:?}");
    let white_at_bottom = app.white_at_bottom();
    app.drag_square("g8", "f6", white_at_bottom);
    app.settle();
    assert!(
        app.shows("practice-solution"),
        "the answer was taken as wrong"
    );
    assert_eq!(squares(&mut app), before);
}

/// 2026-12-02: each engine update (about eight a second) redrew the move list, the board and the
/// review panel, and each worked the review's marks out again: copying the whole review several
/// times a frame and joining every main-line path. They are worked out once per review and main
/// line now: moving along the game and redrawing reuse them, and a changed main line does not.
#[gpui_kit::test]
fn redrawing_a_reviewed_game_reuses_its_marks(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    let mut app = scholars_mate(cx);
    app.click("review-start");
    wait_for_review(&mut app);
    let built = |app: &mut Harness| {
        app.with_window(|_, cx| {
            crate::shell::view::<AnalysisPage>(cx)
                .expect("the analysis board")
                .read(cx)
                .review_marks_built()
        })
    };
    let before = built(&mut app);
    assert!(before > 0, "the reviewed game's marks are worked out");
    for step in [
        "analysis-end",
        "analysis-back",
        "analysis-back",
        "analysis-forward",
    ] {
        app.click(step);
    }
    // The move list draws the marks too.
    app.click("Moves");
    for _ in 0..8 {
        app.cx.update(|cx| {
            crate::shell::view::<AnalysisPage>(cx)
                .expect("the analysis board")
                .update(cx, |_, cx| cx.notify());
        });
        app.settle();
    }
    assert_eq!(built(&mut app), before, "redraws reuse the marks");
    // The last move deleted: the main line changed, so its marks are new.
    app.click("tree-e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7");
    app.click("analysis-more");
    app.click_label("Delete from here");
    app.wait_for("the marks of the new main line", |_, cx| {
        crate::shell::view::<AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).review_marks_built() > before)
    });
}
