//! The page on its own, over the scripted core: what other pages ask of it, and what it asks of
//! them. The app's end-to-end tests (`apps/gpui/src/e2e/analysis.rs`) drive the rest.

use std::rc::Rc;

use gpui_kit::{AppContext as _, Entity};
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus};
use kchess_ui_board::analysis::Open;
use kchess_ui_board::live_game::Pause;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::page::PageView as _;
use kchess_ui_nav::shell::Navigator;
use kchess_ui_nav::testing::OnlyPage;

use crate::AnalysisPage;

const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

/// The page as the shell holds it, alone, answering other pages (`init`), with no session
/// kept from an earlier run.
fn analysis(cx: &mut gpui_kit::TestAppContext) -> (Started, Entity<AnalysisPage>, Rc<OnlyPage>) {
    let (app, page, shell, _) = scripted_analysis(cx);
    (app, page, shell)
}

/// `analysis`, with the scripted core it runs on.
fn scripted_analysis(
    cx: &mut gpui_kit::TestAppContext,
) -> (
    Started,
    Entity<AnalysisPage>,
    Rc<OnlyPage>,
    kchess_ui_app::scripted::Script,
) {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::Session>(None)
        .answer::<calls::EngineStatus>(EngineStatus {
            ready: true,
            path: String::new(),
            bundled: true,
            managed: EngineManaged {
                installed: false,
                path: String::new(),
                version: None,
                bytes: 0,
            },
            can_download: false,
            identity: Some("stockfish".into()),
        });
    let (page, shell) = app.with_window(|window, cx| {
        // What the app starts beside the board that this page reads.
        let library = kchess_contracts::types::Library::default();
        kchess_ui_app::played::init(&library, cx);
        kchess_ui_app::studies::init(&library, cx);
        kchess_ui_app::reviews::init(cx);
        kchess_ui_app::lichess_engines::init(cx);
        kchess_ui_board::ai::init(cx);
        let page = cx.new(|cx| AnalysisPage::create(window, cx));
        let shell = Rc::new(OnlyPage::of(page.clone()));
        cx.set_global(Navigator(shell.clone()));
        crate::init(cx);
        // Shown, as the shell shows it: the engine follows the board from then on.
        AnalysisPage::shown(&page, false, window, cx);
        (page, shell)
    });
    app.cx().run_until_parked();
    (app, page, shell, script)
}

/// A position another page sends (`kchess_ui_board::analysis::Open`), without naming this crate,
/// is shown on the board, and the shell is asked to show the page.
#[gpui_kit::test]
fn a_position_from_another_page_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, shell) = analysis(cx);
    app.with_window(|window, cx| {
        kchess_ui_board::analysis::open(Open::Position(Some(AFTER_E4.into())), window, cx)
    });
    app.cx().run_until_parked();
    let shown = app.with_window(|_, cx| page.read(cx).shown_fen());
    assert_eq!(shown, AFTER_E4);
    assert_eq!(*shell.opened.borrow(), ["Analysis"]);
}

/// The engine is held back while the live game says so, and says why; lent again, it is not.
#[gpui_kit::test]
fn the_engine_says_why_the_live_game_holds_it_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    let ready = |app: &mut Started| app.with_window(|_, cx| page.read(cx).engine_ready());
    assert!(ready(&mut app), "Stockfish is found");
    let pause = |app: &mut Started, pause: Option<Pause>| {
        app.with_window(|_, cx| {
            kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| live.set(pause, false, cx))
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| page.read(cx).engine_text(cx))
    };
    let held = pause(&mut app, Some(Pause::Unverified));
    assert!(held.contains(Pause::Unverified.text()), "{held}");
    let lent = pause(&mut app, None);
    assert!(!lent.contains(Pause::Unverified.text()), "{lent}");
}

/// A review asked for one game, then another game opened before the core answered (it looks a
/// Lichess game up first): the answer, arriving on the second game, is the first game's.
fn review_answered_on_the_next_game(
    cx: &mut gpui_kit::TestAppContext,
    answer: Result<Option<kchess_contracts::types::StoredReview>, &str>,
) -> (Option<String>, String, String) {
    let (mut app, page, _shell, script) = scripted_analysis(cx);
    script.answer::<calls::ReviewGet>(None);
    match answer {
        Ok(stored) => script.answer::<calls::ReviewRequest>(stored),
        Err(message) => script.fail::<calls::ReviewRequest>(message),
    };
    let held = script.hold::<calls::ReviewRequest>();
    let first = app.with_window(|_, cx| {
        page.update(cx, |page, cx| {
            assert!(page.load_pgn("1. e4 e5 2. Nf3 *", cx));
            page.request_review(cx);
            let first = page.mainline_key();
            assert!(page.load_pgn("1. d4 d5 2. c4 *", cx));
            first
        })
    });
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    app.with_window(|_, cx| {
        let page = page.read(cx);
        (
            page.review.request_error.clone(),
            page.review.shown.clone(),
            first,
        )
    })
}

/// The first game's review request failed: why is not shown on the second game.
#[gpui_kit::test]
fn a_failed_review_of_the_game_before_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    let (error, _, _) = review_answered_on_the_next_game(cx, Err("Lichess could not be reached"));
    assert_eq!(error, None);
}

/// The first game's review request was queued: the second game does not show the first's.
#[gpui_kit::test]
fn a_review_of_the_game_before_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    let (_, shown, first) = review_answered_on_the_next_game(cx, Ok(None));
    assert_ne!(shown, first);
}
