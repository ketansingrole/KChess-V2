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

/// A game with a variation and a comment.
const GAME: &str = "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 {Develops} Nc6 *";

/// A game loaded is shown from its start; stepping forward, into and out of a variation, to the
/// end and back follow its tree; a move played where one exists follows it, a new one starts a
/// variation, and promoting it makes it the main line.
#[gpui_kit::test]
fn a_game_is_stepped_through_and_its_variations_edited(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(page.load_pgn(GAME, cx));
            assert_eq!(page.path, "");
            page.forward(cx);
            assert_eq!(page.node().san, "e4");
            page.forward(cx);
            assert_eq!(page.node().san, "e5");
            page.back(cx);
            page.enter_variation(cx);
            assert_eq!(page.node().san, "c5", "the variation");
            page.forward(cx);
            assert_eq!(page.node().san, "Nf3");
            page.exit_variation(cx);
            assert_eq!(page.node().san, "e4", "where it branched off");
            page.go_to_end(cx);
            assert_eq!(page.node().san, "Nc6");
            page.go_to_start(cx);
            page.forward(cx);
            assert!(page.play("e7e5", cx), "the move there is followed");
            assert_eq!(page.node().san, "e5");
            page.back(cx);
            assert!(page.play("e7e6", cx), "a new move");
            assert!(!page.play("e1e8", cx), "an illegal one is refused");
            assert_eq!(page.node().san, "e6");
            page.promote(cx);
            assert!(page.pgn().contains("1. e4 e6"), "{}", page.pgn());
            assert!(page.can_undo());
            page.undo(window, cx);
            assert!(page.pgn().contains("1. e4 e5"), "{}", page.pgn());
            assert!(page.can_redo());
            page.redo(window, cx);
            assert!(page.pgn().contains("1. e4 e6"), "{}", page.pgn());
            page.delete_from_here(window, cx);
            assert_eq!(page.node().san, "e4", "back where the line was cut");
            assert!(!page.pgn().contains("e6"), "{}", page.pgn());
            page.flip(cx);
            assert_eq!(page.orientation_for_test(), shakmaty::Color::Black);
            assert!(page.pgn().contains("Develops"), "the comment stays");
        })
    });
}

/// A move's comment follows what is typed in the notes, and its annotation is set, replaced and
/// taken off again; both are kept in the game's PGN.
#[gpui_kit::test]
fn a_moves_notes_and_annotation_are_kept(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(page.load_pgn(GAME, cx));
            page.show_line(&["e2e4".into(), "e7e5".into(), "g1f3".into()], cx);
            page.sync_notes(window, cx);
            assert_eq!(page.notes.field.read(cx).value().to_string(), "Develops");
            page.focus_notes(window, cx);
            assert!(page.notes.editing);
            page.notes
                .field
                .update(cx, |field, cx| field.set_value("Attacks e5", window, cx));
            page.write_comment(cx);
            assert!(page.pgn().contains("Nf3 { Attacks e5 }"), "{}", page.pgn());
            let path = page.path.clone();
            page.toggle_glyph(&path, 1, cx);
            assert_eq!(page.glyph_of(&path), Some(1));
            page.toggle_glyph(&path, 2, cx);
            assert_eq!(page.glyph_of(&path), Some(2), "replaced");
            page.toggle_glyph(&path, 2, cx);
            assert_eq!(page.glyph_of(&path), None, "taken off");
        })
    });
}

/// A review of `GAME`'s main line, `key` the page's for it: White's second move drops a pawn.
fn review_of(key: String) -> kchess_contracts::types::StoredReview {
    use kchess_contracts::types::{ReviewEval, ReviewSource, StoredReview};
    let eval = |cp: f64, best: &str| {
        Some(ReviewEval {
            cp: Some(cp),
            best: Some(best.to_string()),
            ..ReviewEval::default()
        })
    };
    StoredReview {
        key,
        fen: kchess_ui_board::game::STANDARD_FEN.into(),
        moves: ["e2e4", "e7e5", "g1f3", "b8c6"].map(String::from).to_vec(),
        source: ReviewSource::Local,
        engine: None,
        evals: vec![
            eval(30., "e2e4"),
            eval(30., "e7e5"),
            eval(40., "g1f3"),
            eval(-300., "b8c6"),
            eval(-310., "f1b5"),
        ],
        depth: 20,
        complete: true,
        updated_at: 0,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: Default::default(),
    }
}

/// The accessible names `page` shows, drawn alone, but the board's squares.
fn shown(app: &mut Started, page: &Entity<AnalysisPage>) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    app.draw(page, |window| {
        window
            .elements()
            .iter()
            .filter_map(|element| element.label().map(str::to_string))
            .filter(|label| !label.contains(", "))
            .collect()
    })
}

fn show_tool(app: &mut Started, tool: &str) {
    app.with_window(|_, cx| {
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_nav::page::ViewPreference::AnalysisTool(Some(tool.into())),
        )
    });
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

// The page driven as a person would, by area: each opens it in a window of its own over the
// scripted core (`Board`).
mod editing;
mod engine;
mod import;
mod links;
mod lookups;
mod opens;
mod practice;
mod review;
mod study;

/// The page in a window of its own, as the shell shows it, over a scripted core: what the
/// tests in this module's files drive as a person would, and read as a screen reader would.
pub(crate) struct Board(kchess_ui_board::testing::PageWindow<AnalysisPage>);

impl std::ops::Deref for Board {
    type Target = kchess_ui_board::testing::PageWindow<AnalysisPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Board {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Stockfish found, as the core says on a profile that has it.
fn stockfish(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}

/// The page shown over a scripted core that keeps no session, finds Stockfish and keeps no
/// positions to practise; `script` says what else the core answers before the page opens, and
/// `library` the studies it starts with.
pub(crate) fn open_board(
    cx: &mut gpui_kit::TestAppContext,
    library: kchess_contracts::types::Library,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Board {
    let (mut app, scripted) = Started::scripted(cx);
    scripted
        .answer::<calls::Session>(None)
        .answer::<calls::EngineStatus>(stockfish(true))
        .answer::<calls::Mistakes>(Vec::new())
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::StartAnalysis>(1)
        .answer::<calls::StopAnalysis>(())
        .answer::<calls::CloudEval>(None)
        .answer::<calls::ReviewGet>(None);
    script(&scripted);
    app.with_window(|_, cx| {
        kchess_ui_app::played::init(&library, cx);
        kchess_ui_app::studies::init(&library, cx);
        kchess_ui_app::reviews::init(cx);
        kchess_ui_app::lichess_engines::init(cx);
        kchess_ui_board::ai::init(cx);
        crate::init(cx);
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.));
    let driver = kchess_ui_board::testing::PageWindow::open(app, scripted, size, |window, cx| {
        AnalysisPage::create(window, cx)
    });
    let mut board = Board(driver);
    board.show();
    board
}

/// `open_board` with no studies and nothing else scripted.
pub(crate) fn open(cx: &mut gpui_kit::TestAppContext) -> Board {
    open_board(cx, Default::default(), |_| {})
}

impl Board {
    /// Work on the page and let what it started run.
    pub(crate) fn act<R>(
        &mut self,
        work: impl FnOnce(&mut AnalysisPage, &mut gpui_kit::Context<AnalysisPage>) -> R,
    ) -> R {
        self.on_page(|page, _, cx| work(page, cx))
    }

    /// The game on the board, as its PGN.
    pub(crate) fn pgn(&mut self) -> String {
        self.read(|page| page.pgn())
    }

    /// The move shown, by its SAN ("" at the start).
    pub(crate) fn san(&mut self) -> String {
        self.read(|page| page.node().san.clone())
    }

    pub(crate) fn fen(&mut self) -> String {
        self.read(|page| page.shown_fen())
    }

    /// Load `pgn` on the board, as an import does.
    pub(crate) fn load(&mut self, pgn: &str) {
        let pgn = pgn.to_string();
        self.act(move |page, cx| assert!(page.load_pgn(&pgn, cx), "{pgn}"));
    }

    pub(crate) fn dialog_open(&mut self) -> bool {
        use gpui_kit::component::WindowExt as _;
        self.drawn(|window, cx| window.has_active_dialog(cx))
    }

    /// Let a dialog's or a menu's closing animation end.
    pub(crate) fn after_animations(&mut self) {
        self.wait(std::time::Duration::from_secs(1));
    }

    /// Open the More menu and choose `item`.
    pub(crate) fn more(&mut self, item: &str) {
        self.click("analysis-more");
        self.click_label(item);
        self.after_animations();
    }

    /// Every accessible name drawn.
    pub(crate) fn labels(&mut self) -> Vec<String> {
        use gpui_kit::test::TestQueryExt as _;
        self.drawn(|window, _| {
            window
                .elements()
                .iter()
                .filter_map(|element| element.label().map(str::to_string))
                .collect()
        })
    }

    /// The core is told `event`, as it tells every window.
    pub(crate) fn core_event(&mut self, event: kchess_contracts::CoreEvent) {
        self.in_window(move |_, cx| {
            let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(kchess_ui_app::core::ClientEvent::Event(event))
            });
        });
    }
}
