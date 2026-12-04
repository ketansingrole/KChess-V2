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
    (app, page, shell)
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
