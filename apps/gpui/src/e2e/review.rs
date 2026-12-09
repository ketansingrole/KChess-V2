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

