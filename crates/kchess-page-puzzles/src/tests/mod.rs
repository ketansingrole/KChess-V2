//! The Puzzles page over a scripted core, in a shell holding only it (`PageWindow`), driven as a
//! person would: a puzzle loaded, solved right and wrong, hinted, given up and followed by the
//! next, the modes and difficulty chosen, the puzzle database waited for and failures shown;
//! what the page asked of the core read back. The app's end-to-end tests
//! (`apps/gpui/src/e2e/puzzles.rs`) drive the same over a real core.

mod choices;
mod tabs;
mod train;

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, Puzzle, PuzzleDbStatus, PuzzleDraw, PuzzleProgress, Reply,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::PageTab as _;
use serde_json::{Value, json};

use super::panel::coach_allowed;
use super::{PuzzleStatus, PuzzlesPage, Tab, as_contract, theme_groups, theme_name, themes};
use crate::widgets::{self, format_bytes};
use kchess_contracts::types::LocalLadderQuery;

/// The page as its tests drive it.
pub(super) struct Page {
    driver: PageWindow<PuzzlesPage>,
}

impl std::ops::Deref for Page {
    type Target = PageWindow<PuzzlesPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Page {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// Scholar's mate: White's queen takes f7, one move.
pub(super) fn mate_in_one(id: &str) -> Puzzle {
    puzzle(
        id,
        "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
        &["h5f7"],
    )
}

/// From the start: e4, the reply e5, then Nf3; two moves of White's.
pub(super) fn two_movers(id: &str) -> Puzzle {
    puzzle(
        id,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        &["e2e4", "e7e5", "g1f3"],
    )
}

pub(super) fn puzzle(id: &str, fen: &str, solution: &[&str]) -> Puzzle {
    serde_json::from_value(json!({
        "id": id, "fen": fen, "solution": solution, "rating": 1500,
        "themes": ["mateIn1", "short"],
    }))
    .expect("a puzzle")
}

/// Lichess's next puzzle, with the account's rating.
pub(super) fn drawn(puzzle: Puzzle) -> Reply<PuzzleDraw> {
    Reply::Done(PuzzleDraw {
        puzzle: Some(puzzle),
        glicko: None,
    })
}

/// The profile's data with `accounts` connected.
pub(super) fn data(accounts: &[&str]) -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core,
        accounts: accounts
            .iter()
            .map(|username| Account {
                username: (*username).into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect(),
        game_count: 0,
    }
}

/// The puzzle database as the core reports it: downloaded or not.
pub(super) fn database(installed: bool) -> PuzzleDbStatus {
    PuzzleDbStatus {
        installed,
        count: if installed { 100_000 } else { 0 },
        bytes: if installed { 96 * 1024 * 1024 } else { 0 },
        imported_at: None,
        busy: false,
    }
}

/// Puzzles at `tab`, shown, over a scripted core with no account, no database downloaded, no
/// attempts logged and every write taken; `script` says what else the core answers, and may
/// answer these again, before the page is made.
pub(super) fn open(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    script: impl FnOnce(&Script),
) -> Page {
    let (mut app, core) = Started::scripted(cx);
    core.answer::<calls::SetViewPreference>(())
        .answer::<calls::LoadData>(data(&[]))
        .answer::<calls::PuzzleDbStatus>(database(false))
        .answer::<calls::PuzzleProgress>(PuzzleProgress::default())
        .answer::<calls::RecordPuzzleAttempt>(PuzzleProgress::default());
    script(&core);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        kchess_ui_board::ai::init(cx);
        crate::puzzle_db::init(cx);
        tab.store(cx);
    });
    app.cx().run_until_parked();
    let mut driver = PageWindow::open(app, core, size(), PuzzlesPage::new);
    driver.show();
    Page { driver }
}

/// What the analysis board was asked to open.
#[derive(Clone, Default)]
pub(super) struct Board(Rc<RefCell<Vec<String>>>);

impl Board {
    /// The app's analysis board, for `page`: what it was asked to open, read back.
    pub(super) fn set(page: &mut Page) -> Rc<RefCell<Vec<String>>> {
        let board = Board::default();
        let opened = board.0.clone();
        page.in_window(move |_, cx| cx.set_global(Analysis(Rc::new(board))));
        opened
    }
}

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        let opened = match open {
            Open::Puzzle {
                puzzle,
                wrong_moves,
            } => format!("puzzle {} {}", puzzle.id, wrong_moves.len()),
            _ => "something else".to_string(),
        };
        self.0.borrow_mut().push(opened);
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

/// The first argument of each call to `C`, in order.
pub(super) fn args<C: kchess_contracts::calls::CoreCall>(page: &Page) -> Vec<Value> {
    page.script
        .calls::<C>()
        .into_iter()
        .map(|mut args| args.remove(0))
        .collect()
}

/// The session writes its numbers as floats (`1500.0`); read as JSON into the contract's
/// integer fields they were refused, so a ladder never reached the core. The contract's own
/// check reads them as the core reads what is sent to it.
#[test]
fn the_sessions_whole_floats_reach_the_core_as_integers() {
    let ladder: LocalLadderQuery =
        as_contract(&serde_json::json!({ "from": 600.0, "to": 1800.0, "count": 30.0 }))
            .expect("a ladder");
    assert_eq!((ladder.from, ladder.to, ladder.count), (600, 1800, 30));
    assert!(as_contract::<LocalLadderQuery>(&serde_json::json!({ "from": "x" })).is_err());
}

/// The theme list is the app's own file, read where it is shown.
#[test]
fn every_theme_group_decodes() {
    let groups = theme_groups();
    assert!(!groups.is_empty());
    assert!(groups.iter().all(|group| !group.themes.is_empty()));
}

#[test]
fn a_rated_attempt_has_no_coach_until_it_is_over() {
    assert!(!coach_allowed(true, PuzzleStatus::Playing));
    for over in [
        PuzzleStatus::Solved,
        PuzzleStatus::Failed,
        PuzzleStatus::Revealed,
    ] {
        assert!(coach_allowed(true, over));
    }
    assert!(coach_allowed(false, PuzzleStatus::Playing));
}

#[test]
fn sizes_and_counts_read_plainly() {
    assert_eq!(format_bytes(0.), "0 B");
    assert_eq!(format_bytes(1536.), "1.5 KB");
    assert_eq!(format_bytes(300. * 1024. * 1024.), "300 MB");
    assert_eq!(widgets::format_count(100_000.), "100,000");
    assert_eq!(widgets::format_count(999.), "999");
}

#[test]
fn theme_names_come_from_the_shared_list() {
    let list = themes();
    assert_eq!(list[0].name, "Healthy mix");
    assert_eq!(theme_name("mateIn2", &list), "Mate in 2");
    assert_eq!(theme_name("someNewTheme", &list), "Some New Theme");
}

/// Another page opens Puzzles at what it asked for: a linked puzzle on Daily, an opening's
/// puzzles or a theme on Train.
#[gpui_kit::test]
fn other_pages_open_puzzles_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let mut app = kchess_ui_board::testing::Started::new(cx);
    let shell = app.with_window(|window, cx| {
        crate::puzzle_db::init(cx);
        let page = cx.new(|cx| super::PuzzlesPage::new(window, cx));
        let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        shell
    });
    let tab_and_angle = |app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|_, cx| {
            (
                Tab::stored(cx),
                crate::prefs::get(cx)
                    .puzzle_angle
                    .clone()
                    .unwrap_or_default(),
            )
        })
    };
    app.with_window(|window, cx| {
        Tab::Rush.store(cx);
        super::open_puzzle("abcde".into(), window, cx);
    });
    assert_eq!(tab_and_angle(&mut app).0, Tab::Daily);
    app.with_window(|window, cx| {
        Tab::Rush.store(cx);
        let link = kchess_ui_nav::link::Link::OpeningPuzzles("Sicilian Defense".into());
        kchess_ui_nav::link::follow(link, window, cx);
    });
    let opening = kchess_domain::training::openings::opening_key("Sicilian Defense");
    assert_eq!(tab_and_angle(&mut app), (Tab::Train, opening));
    app.with_window(|window, cx| {
        Tab::Rush.store(cx);
        super::train_theme("fork".into(), window, cx);
    });
    app.cx().run_until_parked();
    assert_eq!(tab_and_angle(&mut app), (Tab::Train, "fork".to_string()));
    assert_eq!(
        *shell.opened.borrow(),
        ["Puzzles", r#"Puzzles:OpeningPuzzles("Sicilian Defense")"#]
    );
}

/// A tab is told it is shown where it is chosen, never while the page draws: History and
/// Stats read the account as they come into view, the page draws the chosen tab's view, and
/// leaving Puzzle Rush ends a run under way.
#[gpui_kit::test]
fn a_tab_is_shown_as_it_is_chosen_and_leaving_rush_ends_its_run(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    use gpui_kit::test::TestWindowExt as _;
    // Lichess, for the account signed in: it answers nothing.
    let server = kchess_testkit::Server::start(|_, out| {
        kchess_testkit::respond(out, 404, "text/plain", b"")
    })
    .expect("a stand-in Lichess");
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    app.with_account("alice", true);
    let (window, page) = app.with_window(|_, cx| {
        crate::puzzle_db::init(cx);
        Tab::Train.store(cx);
        gpui_kit::open_window(Default::default(), cx, |window, cx| {
            cx.new(|cx| super::PuzzlesPage::new(window, cx))
        })
        .expect("a window")
    });
    let choose = |tab: Tab, app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|_, cx| tab.store(cx));
        app.cx().run_until_parked();
        app.cx()
            .update_window(window, |_, window, cx| window.render_frame(cx))
            .expect("the window");
    };
    let shown = |app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|_, cx| {
            let page = page.read(cx);
            (
                page.shown_tab.clone(),
                page.history.is_some(),
                page.stats.is_some(),
            )
        })
    };
    let draws = |id: &'static str, app: &mut kchess_ui_board::testing::Started| {
        app.cx()
            .update_window(window, |_, window, _| window.try_find(id).is_some())
            .expect("the window")
    };
    app.with_window(|window, cx| page.update(cx, |page, cx| page.shown(window, cx)));
    assert_eq!(shown(&mut app), ("train".into(), false, false));

    choose(Tab::History, &mut app);
    assert_eq!(shown(&mut app), ("history".into(), true, false));
    assert!(draws("puzzle-history", &mut app));
    let history = app.with_window(|_, cx| page.read(cx).history.clone().expect("History"));
    // The core and Lichess answer in real time: the tab is drawn again once both have, so
    // what it shows (and what this test runs) does not depend on how fast they were.
    app.wait_for("History's progress and activity", |_, cx| {
        let history = history.read(cx);
        history.progress_known && !history.loading.busy()
    });
    choose(Tab::History, &mut app);
    assert!(!draws("puzzles-history-loading", &mut app));
    assert_eq!(
        app.with_window(|_, cx| history.read(cx).account.clone()),
        "alice"
    );
    assert!(app.with_window(|_, cx| page.read(cx).daily.is_none()));
    choose(Tab::Stats, &mut app);
    assert_eq!(shown(&mut app), ("stats".into(), true, true));
    assert!(draws("puzzle-stats", &mut app));
    let stats = app.with_window(|_, cx| page.read(cx).stats.clone().expect("Stats"));
    app.wait_for("Stats' dashboard and rating history", |_, cx| {
        !stats.read(cx).loading.busy()
    });
    choose(Tab::Stats, &mut app);
    assert_eq!(
        app.with_window(|_, cx| stats.read(cx).account.clone()),
        "alice"
    );
    choose(Tab::Daily, &mut app);
    let daily = app.with_window(|_, cx| page.read(cx).daily.clone().expect("Daily"));
    app.wait_for("the daily puzzle", |_, cx| !daily.read(cx).loading);
    choose(Tab::Daily, &mut app);

    choose(Tab::Rush, &mut app);
    assert_eq!(shown(&mut app).0, "rush");
    let rush = app.with_window(|_, cx| page.read(cx).rush.clone().expect("Rush is drawn"));
    app.with_window(|_, cx| rush.update(cx, |rush, _| rush.stage = super::rush::Stage::Running));
    choose(Tab::Train, &mut app);
    assert!(app.with_window(|_, cx| rush.read(cx).stage != super::rush::Stage::Running));
}

/// The command palette offers each of the page's tabs.
#[gpui_kit::test]
fn each_tab_is_a_place_to_go(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let places = cx.read(|cx| super::PuzzlesPage::places(cx).len());
    assert_eq!(places, Tab::ALL.len());
}
