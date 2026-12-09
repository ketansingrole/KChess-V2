//! Books over a scripted core, in a shell holding only it: a PDF opened from the Open dialog, its
//! diagrams set up on the board with a click, moves played and taken back on them, the next and
//! previous diagram over pages without any, the book scrolled through, a file that is no PDF
//! refused, the shelf of books opened before, the page shown again on the book where it was left,
//! Edit position and Analyse as the link and the analysis board's open they are, and the engine
//! held back by a live Lichess game. The app's end-to-end tests (`apps/gpui/src/e2e/books.rs`)
//! drive what needs the whole app: a restart, and the board editor and analysis board themselves.

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{InputEvent as _, Modifiers, Pixels};
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus};
use kchess_domain::variant::Setup;
use kchess_ui_board::live_game::Pause;
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use shakmaty::Color;

use super::testing::{BACK_RANK, ENDING, ITALIAN, book};
use super::{BooksPage, diagram_id};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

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

/// The page as its tests drive it (`PageWindow`), the analysis board it sends diagrams to, and
/// where the test's books are written.
struct Books {
    driver: PageWindow<BooksPage>,
    board: RecordingBoard,
    folder: tempfile::TempDir,
}

impl std::ops::Deref for Books {
    type Target = PageWindow<BooksPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Books {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

/// The size of the page's window.
fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// The page shown in a window of its own, in a shell holding only it, over a scripted core with
/// the engine ready and no book opened before.
fn open(cx: &mut gpui_kit::TestAppContext) -> Books {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::EngineStatus>(engine_status(true))
        .answer::<calls::StartAnalysis>(1)
        .answer::<calls::StopAnalysis>(());
    let board = app.with_window(|_, cx| RecordingBoard::install(cx));
    let driver = PageWindow::open(app, script, size(), BooksPage::new).with_next_frame();
    let mut books = Books {
        driver,
        board,
        folder: tempfile::tempdir().expect("a folder"),
    };
    books.show();
    books
}

impl Books {
    /// The page left, and a new one shown, as when the app starts again on the same profile:
    /// what was kept is the view preferences alone.
    fn reopen(&mut self) {
        let page = self.page.clone();
        self.in_window(move |window, cx| BooksPage::hidden(&page, window, cx));
        self.driver.reopen(Some(size()), BooksPage::new);
        self.show();
    }

    /// A book of `pages` written as `name`.
    fn write(&self, name: &str, pages: &[&[&str]]) -> std::path::PathBuf {
        let path = self.folder.path().join(name);
        std::fs::write(&path, book(pages)).expect("the book written");
        path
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
        self.read_with(|page, cx| page.board_fen(cx))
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
        self.read(|page| page.page)
    }

    fn problem(&mut self) -> Option<String> {
        self.read(|page| page.problem.as_ref().map(ToString::to_string))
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
}

