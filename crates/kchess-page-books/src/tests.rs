//! Books over a scripted core, in a shell holding only it: a PDF opened from the Open dialog, its
//! diagrams set up on the board with a click, moves played and taken back on them, the next and
//! previous diagram over pages without any, the book scrolled through, a file that is no PDF
//! refused, the shelf of books opened before, the page shown again on the book where it was left,
//! Edit position and Analyse as the link and the analysis board's open they are, and the engine
//! held back by a live Lichess game. The app's end-to-end tests (`apps/gpui/src/e2e/books.rs`)
//! drive what needs the whole app: a restart, and the board editor and analysis board themselves.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Pixels, Point, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus};
use kchess_domain::variant::Setup;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::live_game::Pause;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use kchess_ui_nav::testing::OnlyPage;
use shakmaty::Color;

use super::testing::{BACK_RANK, ENDING, ITALIAN, book};
use super::{BooksPage, Listed, diagram_id};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// What the analysis board was asked to open: each position set up, facing its way.
#[derive(Clone, Default)]
struct Board(Rc<RefCell<Vec<(Setup, Color)>>>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        if let Open::Setup { setup, orientation } = open {
            self.0.borrow_mut().push((setup, orientation));
        }
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

fn engine_status(ready: bool) -> EngineStatus {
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

struct Books {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<BooksPage>,
    shell: Rc<OnlyPage>,
    board: Board,
    /// Where the test's books are written.
    folder: tempfile::TempDir,
}

/// A Books page in a window of its own, as the shell makes it.
fn make_page(app: &mut Started) -> (WindowHandle<gpui_kit::base::Root>, Entity<BooksPage>) {
    app.with_window(|_, cx| {
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (window, page) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| BooksPage::new(window, cx))
        })
        .expect("a window");
        let window = window
            .downcast::<gpui_kit::base::Root>()
            .expect("the window's root");
        (window, page)
    })
}

/// The page shown in a window of its own, in a shell holding only it, over a scripted core with
/// the engine ready and no book opened before.
fn open(cx: &mut gpui_kit::TestAppContext) -> Books {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::EngineStatus>(engine_status(true))
        .answer::<calls::StartAnalysis>(1)
        .answer::<calls::StopAnalysis>(());
    let board = Board::default();
    let analysis = board.clone();
    app.with_window(|_, cx| cx.set_global(Analysis(Rc::new(analysis))));
    let (window, page) = make_page(&mut app);
    let shell = Rc::new(OnlyPage::of(page.clone()));
    let mut books = Books {
        app,
        script,
        window,
        page,
        shell,
        board,
        folder: tempfile::tempdir().expect("a folder"),
    };
    books.show();
    books
}

impl Books {
    /// The shell shows the page.
    fn show(&mut self) {
        let shell = self.shell.clone();
        let page = self.page.clone();
        self.in_window(move |window, cx| {
            cx.set_global(kchess_ui_nav::shell::Navigator(shell));
            BooksPage::shown(&page, false, window, cx);
        });
    }

    /// The page left, and a new one shown, as when the app starts again on the same profile:
    /// what was kept is the view preferences alone.
    fn reopen(&mut self) {
        let page = self.page.clone();
        self.in_window(move |window, cx| BooksPage::hidden(&page, window, cx));
        let (window, page) = make_page(&mut self.app);
        self.window = window;
        self.page = page.clone();
        self.shell = Rc::new(OnlyPage::of(page));
        self.show();
    }

    /// A book of `pages` written as `name`.
    fn write(&self, name: &str, pages: &[&[&str]]) -> std::path::PathBuf {
        let path = self.folder.path().join(name);
        std::fs::write(&path, book(pages)).expect("the book written");
        path
    }

    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    /// Work in the page's window, as the shell acts there.
    fn in_window<R>(
        &mut self,
        work: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
    ) -> R {
        let result = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| work(window, cx))
            .expect("the window");
        self.app.cx().run_until_parked();
        result
    }

    fn read<R>(&mut self, read: impl FnOnce(&BooksPage, &gpui_kit::App) -> R) -> R {
        let page = self.page.clone();
        self.app.cx().update(|cx| read(page.read(cx), cx))
    }

    /// Draw until `ready` holds: a page drawn lays out the book's list, which asks for the pages
    /// it shows to be drawn.
    fn wait_for(&mut self, what: &str, mut ready: impl FnMut(&mut gpui_kit::Window) -> bool) {
        for _ in 0..20 {
            if self.drawn(|window, _| ready(window)) {
                return;
            }
        }
        panic!("{what} never came");
    }

    fn wait_for_label(&mut self, label: &str) {
        let named = label.to_string();
        self.wait_for(&format!("{label:?} shown"), move |window| {
            window.try_find_by_label(&named).is_some()
        });
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    fn shows_label(&mut self, label: &str) -> bool {
        self.drawn(|window, _| window.try_find_by_label(label).is_some())
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    /// Press where the element named `label` is drawn, as a pointer would.
    fn click_label(&mut self, label: &str) {
        let at = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.drawn(|window, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        });
        self.app.cx().run_until_parked();
    }

    /// Answer the Open dialog the page asked for with `path`, or cancel it.
    fn choose_file(&mut self, path: Option<&std::path::Path>) {
        self.app.cx().run_until_parked();
        assert!(self.app.cx().did_prompt_for_paths(), "no open dialog");
        let chosen = path.map(|path| vec![path.to_path_buf()]);
        self.app.cx().simulate_path_prompt_response(move |_| chosen);
        self.app.cx().run_until_parked();
    }

    /// Open the book at `path` from the page's one Open book.
    fn open_book(&mut self, path: &std::path::Path) {
        self.click("books-open-empty");
        self.choose_file(Some(path));
    }

    /// Where square `square` ("e2") is drawn on the board, White at the bottom.
    fn square(&mut self, square: &str) -> Point<Pixels> {
        let board = self.drawn(|window, _| window.find("chess-board").bounds());
        let side = board.size.width / 8.;
        let file = f32::from(square.as_bytes()[0] - b'a');
        let rank = f32::from(square.as_bytes()[1] - b'1');
        board.origin + gpui_kit::point(side * (file + 0.5), side * (7. - rank + 0.5))
    }

    /// Drag a piece from one square to another.
    fn drag_square(&mut self, from: &str, to: &str) {
        let (from, to) = (self.square(from), self.square(to));
        self.drawn(|window, cx| window.drag(from, to, cx));
        self.app.cx().run_until_parked();
    }

    /// Scroll the book by `delta` over its pages, as a wheel would.
    fn scroll_book(&mut self, delta: Pixels) {
        let at = self.drawn(|window, _| window.find("book-pages").bounds().center());
        self.drawn(|window, cx| {
            let event = gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), delta)),
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        self.app.cx().run_until_parked();
    }

    fn fen(&mut self) -> String {
        self.drawn(|_, _| ());
        self.read(|page, cx| page.board_fen(cx))
    }

    fn wait_for_fen(&mut self, fen: &str) {
        for _ in 0..20 {
            if self.fen() == fen {
                return;
            }
        }
        assert_eq!(self.fen(), fen);
    }

    /// The page read.
    fn page_read(&mut self) -> usize {
        self.read(|page, _| page.page)
    }

    fn problem(&mut self) -> Option<String> {
        self.read(|page, _| page.problem.as_ref().map(ToString::to_string))
    }

    /// How many controls named Open book the page shows.
    fn open_book_buttons(&mut self) -> usize {
        self.drawn(|window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| e.visible() && e.label() == Some("Open book"))
                .count()
        })
    }

    /// What the engine's head says.
    fn engine_says(&mut self) -> String {
        let page = self.page.clone();
        self.app.cx().update(|cx| {
            page.update(cx, |page, cx| {
                let on = page.engine_on(cx);
                page.engine_status(on, page.ended(), cx).to_string()
            })
        })
    }

    /// The live Lichess game holds engine help back for `pause`, or lends it.
    fn pause(&mut self, pause: Option<Pause>) {
        self.app.cx().update(|cx| {
            kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| live.set(pause, false, cx))
        });
        self.app.cx().run_until_parked();
    }

    /// The FEN of each search the page started.
    fn searches(&self) -> Vec<String> {
        self.script
            .calls::<calls::StartAnalysis>()
            .into_iter()
            .filter_map(|args| {
                args.first()
                    .and_then(|request| request.get("fen"))
                    .and_then(|fen| fen.as_str())
                    .map(str::to_string)
            })
            .collect()
    }

    /// The links the page followed, as the shell recorded them.
    fn followed(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
    }
}

/// A book with no diagram set up yet is kept with no `diagram` at all: the core refuses a
/// preference holding null, which once lost the whole list.
#[test]
fn a_book_without_a_diagram_is_kept_without_null() {
    let book = Listed {
        path: "/books/Tactics.pdf".into(),
        page: 3,
        pages: 120,
        opened: 1.,
        diagram: None,
    };
    let kept = serde_json::to_value(vec![book.clone()]).expect("serialised");
    assert_eq!(
        kept,
        serde_json::json!([{"path": "/books/Tactics.pdf", "page": 3, "pages": 120, "opened": 1.0}])
    );
    assert_eq!(
        serde_json::from_value::<Vec<Listed>>(kept).expect("read back"),
        vec![book]
    );
}

/// A book opened from the Open dialog shows its first page with its diagrams outlined; a click
/// sets one up on the board, where its moves are played and taken back; Next diagram goes on to
/// the page's next and then over a page without diagrams to the next one's first, and back the
/// same way; the side to move can be switched. Shown again, the page opens the book where it was
/// left, and the moves played from a diagram are listed, a click on one going back to it.
#[gpui_kit::test]
fn a_book_s_diagrams_are_set_up_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN, ENDING], &[], &[BACK_RANK]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 2 on page 1");

    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);
    // Qxf7 is mate; taken back, the diagram is as it was.
    books.drag_square("h5", "f7");
    books.wait_for_fen("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 1");
    // The side to move now, switched only at the diagram: switching starts its moves again.
    let side = books.drawn(|window, _| window.find_by_label("Black to move").disabled());
    assert_eq!(side, Some(true));
    books.click("books-take-back");
    books.wait_for_fen(ITALIAN);

    books.click("books-next-diagram");
    books.wait_for_fen(ENDING);
    books.click("books-side");
    books.wait_for_fen("8/5k2/8/3K4/8/8/4P3/8 b - - 0 1");
    // Past the page's last diagram: over the page of text alone to the next diagram's page.
    books.click("books-next-diagram");
    books.wait_for_fen(BACK_RANK);
    assert_eq!(books.page_read(), 2);
    // And back: the last diagram of the page before the text.
    books.click("books-previous-diagram");
    books.wait_for_fen(ENDING);
    assert_eq!(books.page_read(), 0);
    books.click("books-next-diagram");
    books.wait_for_fen(BACK_RANK);
    assert_eq!(books.page_read(), 2);

    // Shown again, the book is open on the page it was left on, its diagram set up again.
    books.reopen();
    books.wait_for_label("Diagram 1 on page 3");
    assert_eq!(books.page_read(), 2);
    books.wait_for_fen(BACK_RANK);
    books.click(diagram_id(2, 0));
    books.wait_for_fen(BACK_RANK);

    // The moves played from it are listed as the game pages list them, and a click on one goes
    // back to it.
    books.drag_square("g1", "f1");
    let after_king = "6k1/5ppp/8/8/8/8/5PPP/3R1K2 b - - 1 1";
    books.wait_for_fen(after_king);
    books.drag_square("g8", "f8");
    books.wait_for_fen("5k2/5ppp/8/8/8/8/5PPP/3R1K2 w - - 2 2");
    let selected = books.drawn(|window, _| window.find(("move", 1usize)).selected());
    assert_eq!(selected, Some(true));
    books.click(("move", 0usize));
    books.wait_for_fen(after_king);
    assert!(!books.shows(("move", 1usize)));
    // Back to the diagram, the moves gone.
    books.click("books-restart");
    books.wait_for_fen(BACK_RANK);
    assert!(!books.shows(("move", 0usize)));
}

/// The book scrolls on from page to page as a printed one is leafed through: the page read
/// follows the scroll, the pages come into view drawn with their diagrams outlined, and one
/// scrolled to is set up with a click.
#[gpui_kit::test]
fn a_book_scrolls_from_page_to_page(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write(
        "Endings.pdf",
        &[&[ITALIAN], &[], &[], &[ENDING], &[BACK_RANK]],
    );
    books.open_book(&path);
    books.wait_for_label("Diagram 1 on page 1");
    assert_eq!(books.page_read(), 0);

    for _ in 0..40 {
        if books.page_read() == 3 {
            break;
        }
        books.scroll_book(gpui_kit::px(-120.));
    }
    assert_eq!(books.page_read(), 3);
    books.wait_for_label("Diagram 1 on page 4");
    books.click(diagram_id(3, 0));
    books.wait_for_fen(ENDING);
    // Next diagram goes on from there, and the page read with it.
    books.click("books-next-diagram");
    books.wait_for_fen(BACK_RANK);
    assert_eq!(books.page_read(), 4);
    // The pager turns back a page.
    books.click("books-previous-page");
    assert_eq!(books.page_read(), 3);
}

/// What is no PDF is refused with a line saying so, and the page stays ready to open another.
#[gpui_kit::test]
fn a_file_that_is_no_book_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.folder.path().join("notes.pdf");
    std::fs::write(&path, b"Not a PDF at all").expect("the file written");
    books.open_book(&path);
    assert_eq!(
        books.problem().as_deref(),
        Some("That file is not a PDF KChess can read")
    );
    assert!(books.shows("books-problem"));
    assert!(books.shows("books-open-empty"));
}

/// Edit position sends the board's position to the board editor as a link, and Analyse opens it
/// on the analysis board with the moves played from the diagram, each facing the board's way.
#[gpui_kit::test]
fn a_diagram_goes_on_to_the_editor_and_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);

    books.click("books-edit");
    assert_eq!(
        books.followed(),
        [format!(
            "Editor:{:?}",
            Link::EditPosition {
                setup: Setup::standard_at(ITALIAN),
                orientation: Color::White,
            }
        )]
    );

    let mate = "r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 1";
    books.drag_square("h5", "f7");
    books.wait_for_fen(mate);
    books.click("books-flip");
    books.click("books-analyse");
    assert_eq!(
        *books.board.0.borrow(),
        [(Setup::standard_at(mate), Color::Black)]
    );
}

/// A closed book is listed with the others opened, each going on where it was left, its diagram
/// on the board again; a book whose file moved is found again, and one is taken off the list.
/// The shelf ends with a card to open another, and an open book's toolbar has none to repeat it.
#[gpui_kit::test]
fn closed_books_are_listed_to_go_on_with(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let tactics = books.write("Tactics.pdf", &[&[ITALIAN]]);
    let endings = books.write("Endings.pdf", &[&[], &[ENDING]]);
    books.open_book(&tactics);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);

    // Another book, from the shelf the toolbar goes back to: its diagram on its second page.
    // The toolbar has no Open book of its own to repeat the shelf's.
    assert_eq!(books.open_book_buttons(), 0, "an open book's toolbar");
    books.click("books-close");
    books.click("books-add");
    books.choose_file(Some(&endings));
    books.wait_for_label("Diagram 1 on page 2");
    books.click("books-next-diagram");
    books.wait_for_fen(ENDING);

    // Closed, both are listed, the latest first.
    books.click("books-close");
    books.wait_for_label("Continue Endings");
    books.wait_for_label("Continue Tactics");
    let first = books.drawn(|window, _| {
        let at = |label: &str| window.find_by_label(label).bounds().origin.x;
        at("Continue Endings") < at("Continue Tactics")
    });
    assert!(first, "the latest book first");
    books.wait_for_fen(START_FEN);
    // The shelf's last card asks for another file, the one Open book on the page.
    assert_eq!(books.open_book_buttons(), 1, "the shelf");
    books.click("books-add");
    books.choose_file(None);

    // Each goes on with its diagram on the board.
    books.click_label("Continue Tactics");
    books.wait_for_fen(ITALIAN);
    books.click("books-close");
    books.click_label("Continue Endings");
    books.wait_for_fen(ENDING);
    assert_eq!(books.page_read(), 1);

    // Its file moved: found again, it goes on where it was.
    let moved = books.folder.path().join("Tactics, moved.pdf");
    std::fs::rename(&tactics, &moved).expect("the file moved");
    books.click("books-close");
    books.wait_for_label("Locate Tactics");
    books.click_label("Locate Tactics");
    books.choose_file(Some(&moved));
    books.wait_for_fen(ITALIAN);

    // Taken off the list, a book is gone from it.
    books.click("books-close");
    books.wait_for_label("Continue Endings");
    books.click_label("Actions for Endings");
    books.click_label("Remove from list");
    assert!(!books.shows_label("Continue Endings"));
    books.wait_for_label("Continue Tactics, moved");
    let kept: Vec<String> = books.read(|_, cx| {
        crate::prefs::get(cx)
            .books
            .iter()
            .flatten()
            .map(|book| book.path.clone())
            .collect()
    });
    assert_eq!(kept, [moved.to_string_lossy().into_owned()]);
}

/// Stockfish under the board is off until asked for, then searches the diagram's position and
/// each one played from it; a live Lichess game holds it back, the switch with it, until the game
/// is over and the page is shown again.
/// A live game that starts while Books is on screen stops its search and takes its arrows off
/// the board at once, not when the page is next shown; once the game is over, it searches again.
#[gpui_kit::test]
fn a_live_game_started_on_screen_stops_the_engine_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);
    books.click("books-engine");
    assert_eq!(books.searches(), [ITALIAN]);
    let stops = books.script.count::<calls::StopAnalysis>();

    books.pause(Some(Pause::LiveGame));
    assert!(
        books.script.count::<calls::StopAnalysis>() > stops,
        "the search stops when the game starts"
    );
    assert_eq!(books.engine_says(), "Paused during your game");
    assert!(
        books.read(|page, cx| !page.engine_active(cx)),
        "the engine follows the board no more, so no arrows are drawn"
    );

    books.pause(None);
    assert_eq!(
        books.searches(),
        [ITALIAN, ITALIAN],
        "searched again after the game"
    );
}

#[gpui_kit::test]
fn the_engine_follows_the_board_unless_a_live_game_holds_it_back(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);
    assert_eq!(books.engine_says(), "Off");
    assert!(books.searches().is_empty());

    books.click("books-engine");
    assert_eq!(books.searches(), [ITALIAN]);
    books.drag_square("c4", "b5");
    let pinned = "r1bqkb1r/pppp1ppp/2n2n2/1B2p2Q/4P3/8/PPPP1PPP/RNB1K1NR b KQkq - 1 1";
    books.wait_for_fen(pinned);
    assert_eq!(books.searches(), [ITALIAN, pinned]);

    // A live game starts: the page is left for it, and shown again it searches nothing.
    books.pause(Some(Pause::LiveGame));
    let page = books.page.clone();
    books.in_window(move |window, cx| BooksPage::hidden(&page, window, cx));
    books.show();
    assert_eq!(books.engine_says(), "Paused during your game");
    let switch = books.drawn(|window, _| window.find("books-engine").disabled());
    assert_eq!(switch, Some(true));
    books.drag_square("f6", "e4");
    assert_eq!(books.searches().len(), 2, "no search during a live game");

    // Over, the page on screen searches the board's position at once, and again when it is next
    // shown.
    books.pause(None);
    assert_eq!(
        books.searches().len(),
        3,
        "searched as soon as the game was over"
    );
    assert_ne!(books.engine_says(), "Paused during your game");
    let page = books.page.clone();
    books.in_window(move |window, cx| BooksPage::hidden(&page, window, cx));
    books.show();
    let searches = books.searches();
    assert_eq!(searches.len(), 4);
    assert_eq!(searches[2], searches[3], "the same position, shown again");
}
