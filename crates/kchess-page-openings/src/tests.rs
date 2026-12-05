//! The Openings page over a scripted core, in a shell holding only it: the families under their
//! first move, a search and a line opened, stepped back and left, the openings seen lately and
//! their pictures, the line's description and popularity, the ways to train and analyse it, and
//! what the page shows when its lookups fail.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Pixels, Point, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{DescriptionBlock, OpeningDescription, PopularityMonth};
use kchess_ui_app::prefs::ViewPreference;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use kchess_ui_nav::testing::OnlyPage;
use shakmaty::Color;

use super::{Action, OpeningChoice, OpeningsPage};

const KIESERITZKY: &str = "King's Gambit Accepted: Kieseritzky Gambit";

/// The Kieseritzky Gambit's moves, 1. e4 e5 2. f4 exf4 3. Nf3 g5 4. h4 g4 5. Ne5.
const KIESERITZKY_LINE: [&str; 9] = [
    "e2e4", "e7e5", "f2f4", "e5f4", "g1f3", "g7g5", "h2h4", "g5g4", "f3e5",
];

fn description() -> OpeningDescription {
    OpeningDescription {
        title: "Kieseritzky Gambit".into(),
        url: "https://en.wikibooks.org/wiki/Chess_Opening_Theory".into(),
        blocks: vec![
            DescriptionBlock {
                heading: false,
                text: "White gives a pawn for quick play.".into(),
            },
            DescriptionBlock {
                heading: true,
                text: "History".into(),
            },
        ],
        fetched_at: 0,
    }
}

/// A year of months, each with a tenth of the games.
fn year() -> Vec<PopularityMonth> {
    (1..=12)
        .map(|month| PopularityMonth {
            month: format!("2025-{month:02}"),
            share: 0.1,
            games: 100,
        })
        .collect()
}

/// What the analysis board was asked to open, by its moves.
#[derive(Clone, Default)]
struct Board(Rc<RefCell<Vec<Vec<String>>>>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        if let Open::Line(moves) = open {
            self.0.borrow_mut().push(moves);
        }
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

/// What the page keeps of its pictures, for the tests to read.
impl OpeningsPage {
    /// The corners of each preview board kept, by position and whether it sits in a card.
    fn preview_corners(&self, cx: &gpui_kit::App) -> Vec<(bool, gpui_kit::Corners<Pixels>)> {
        self.previews
            .kept()
            .map(|((_, in_card), board)| (*in_card, board.read(cx).state().corners))
            .collect()
    }

    /// The preview boards kept, by position and whether each sits in a card.
    fn kept_previews(&self) -> std::collections::BTreeMap<(String, bool), gpui_kit::EntityId> {
        self.previews
            .kept()
            .map(|(key, board)| (key.clone(), board.entity_id()))
            .collect()
    }
}

struct Openings {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<OpeningsPage>,
    shell: Rc<OnlyPage>,
    board: Board,
}

/// The page in a window of its own, in a shell holding only it, over a scripted core that
/// describes every line and gives it a year of popularity; the page is shown as the sidebar
/// shows it.
fn open(cx: &mut gpui_kit::TestAppContext) -> Openings {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::OpeningDescription>(Some(description()))
        .answer::<calls::OpeningPopularity>(year());
    app.cx().run_until_parked();
    let board = Board::default();
    let analysis = board.clone();
    let (window, page) = app.with_window(|_, cx| {
        cx.set_global(Analysis(Rc::new(analysis)));
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1600.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (window, page) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| OpeningsPage::new(window, cx))
        })
        .expect("a window");
        let window = window
            .downcast::<gpui_kit::base::Root>()
            .expect("the window's root");
        (window, page)
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    let mut openings = Openings {
        app,
        script,
        window,
        page,
        shell,
        board,
    };
    openings.shown();
    openings
}

impl Openings {
    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    /// Work on the page, in its window.
    fn update<R>(
        &mut self,
        work: impl FnOnce(
            &mut OpeningsPage,
            &mut gpui_kit::Window,
            &mut gpui_kit::Context<OpeningsPage>,
        ) -> R,
    ) -> R {
        let page = self.page.clone();
        let result = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                page.update(cx, |page, cx| work(page, window, cx))
            })
            .expect("the window");
        self.app.cx().run_until_parked();
        result
    }

    fn read<R>(&mut self, read: impl FnOnce(&OpeningsPage, &gpui_kit::App) -> R) -> R {
        let page = self.page.clone();
        self.app.cx().update(|cx| read(page.read(cx), cx))
    }

    /// The page shown again from the sidebar.
    fn shown(&mut self) {
        let page = self.page.clone();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                OpeningsPage::shown(&page, false, window, cx)
            })
            .expect("the window");
        self.app.cx().run_until_parked();
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some_and(|element| element.visible()))
    }

    fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| {
            window
                .try_find(id)
                .and_then(|element| element.label().map(str::to_string))
        })
    }

    fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.selected()))
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    fn press(&mut self, key: &str) {
        self.drawn(|window, cx| window.press(key, cx));
        self.app.cx().run_until_parked();
    }

    /// Press where the element named `label` is drawn, as a pointer would: a field.
    fn click_label(&mut self, label: &str) {
        let at: Point<Pixels> = self.drawn(|window, _| {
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

    /// Let `time` pass on GPUI's clock.
    fn wait(&mut self, time: std::time::Duration) {
        self.app.cx().executor().advance_clock(time);
        self.app.cx().run_until_parked();
    }

    fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        // The search waits a moment for more letters.
        self.app
            .cx()
            .executor()
            .advance_clock(std::time::Duration::from_millis(200));
        self.app.cx().run_until_parked();
    }

    /// Scroll the list of openings, down and then back up, until `id` is in view.
    fn reveal(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for step in (0..40).map(|_| -300.).chain((0..80).map(|_| 300.)) {
            if self.shows(id.clone()) {
                return;
            }
            self.drawn(|window, cx| {
                let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(step));
                window.scroll("openings", gpui_kit::ScrollDelta::Pixels(by), cx);
            });
        }
        panic!("{id:?} never came into view");
    }

    /// Search for the Kieseritzky Gambit and open it.
    fn open_kieseritzky(&mut self) {
        self.click_label("Search openings");
        self.type_text("kieseritzky");
        self.click(format!("result-{KIESERITZKY}"));
        assert_eq!(self.label("opening-title").as_deref(), Some(KIESERITZKY));
    }

    fn set_recent(&mut self, choices: Vec<OpeningChoice>) {
        self.app.with_window(|_, cx| {
            kchess_ui_app::prefs::set(cx, ViewPreference::RecentOpenings(Some(choices)))
        });
        self.app.cx().run_until_parked();
    }

    /// The links the page followed, as the shell recorded them.
    fn followed(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
    }
}

fn choice(line: &str) -> OpeningChoice {
    OpeningChoice {
        name: line.to_string(),
        moves: line.split(' ').map(str::to_string).collect(),
    }
}

/// Every family is listed under its first move: a family's variations open and close, and
/// another first move lists its own families instead.
#[gpui_kit::test]
fn the_families_are_listed_under_their_first_move(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    assert_eq!(openings.selected(("openings-group", 0usize)), Some(true));
    openings.reveal("toggle-King's Gambit");
    assert!(!openings.shows("open-Slav Defense"));

    assert!(!openings.shows("open-King's Gambit Accepted"));
    openings.click("toggle-King's Gambit");
    assert!(openings.shows("open-King's Gambit Accepted"));
    openings.click("toggle-King's Gambit");
    assert!(!openings.shows("open-King's Gambit Accepted"));

    openings.reveal(("openings-group", 1usize));
    openings.click(("openings-group", 1usize));
    openings.reveal("open-Slav Defense");
    assert!(!openings.shows("toggle-King's Gambit"));
    // The browser asks nothing of the core.
    assert_eq!(openings.script.count::<calls::OpeningDescription>(), 0);
}

/// A search finds an opening; opened, its moves step back through the line, it is described
/// and its popularity charted, and back in the browser the search is gone.
#[gpui_kit::test]
fn a_search_opens_a_line_that_steps_back_and_is_described(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.open_kieseritzky();
    assert_eq!(
        openings.label(("opening-move", 0usize)).as_deref(),
        Some("e4")
    );
    assert_eq!(
        openings.label(("opening-move", 8usize)).as_deref(),
        Some("Ne5")
    );
    // The line's description and its last move's popularity, asked for its moves.
    let asked = openings.script.calls::<calls::OpeningDescription>();
    assert_eq!(
        asked.last().expect("a description asked")[0],
        serde_json::json!(KIESERITZKY_LINE)
    );
    assert!(openings.shows("description-more"));
    assert_eq!(openings.read(|page, _| page.popularity_months), 12);
    assert_eq!(openings.read(|page, _| page.popularity_san.clone()), "Ne5");

    openings.click(("opening-move", 2usize));
    assert_eq!(
        openings.label("opening-title").as_deref(),
        Some("King's Gambit")
    );
    assert!(!openings.shows(("opening-move", 3usize)));
    assert_eq!(openings.read(|page, _| page.popularity_san.clone()), "f4");

    openings.click("all-openings");
    assert!(!openings.shows("opening-title"));
    assert!(!openings.shows(format!("result-{KIESERITZKY}")));
}

/// A move typed that the line's position cannot take is refused with a word, and the line
/// stays as it was.
#[gpui_kit::test]
fn a_typed_move_the_position_cannot_take_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.open_kieseritzky();
    openings.click_label("Enter a chess move in SAN or UCI");
    openings.type_text("Ka8");
    openings.press("enter");
    assert_eq!(
        openings.label("move-box-message").as_deref(),
        Some("Enter a legal move, such as Nf3 or g1f3")
    );
    assert!(!openings.shows(("opening-move", 9usize)));

    // One it can take goes on with the line.
    openings.click_label("Enter a chess move in SAN or UCI");
    openings.press("secondary-a");
    openings.type_text("Nf6");
    openings.press("enter");
    assert_eq!(
        openings.label(("opening-move", 9usize)).as_deref(),
        Some("Nf6")
    );
}

/// The openings just seen are listed under Recent, newest first, and a page made afresh lists
/// them too; one opens again from there.
#[gpui_kit::test]
fn the_openings_just_seen_are_listed_and_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    assert!(!openings.shows(format!("recent-{KIESERITZKY}")));
    openings.open_kieseritzky();
    openings.click(("opening-move", 2usize));
    openings.click("all-openings");
    assert!(openings.shows("recent-King's Gambit"));
    assert!(openings.shows(format!("recent-{KIESERITZKY}")));
    let recent: Vec<String> = openings.read(|_, cx| {
        OpeningsPage::recent(cx)
            .into_iter()
            .map(|choice| choice.name)
            .collect()
    });
    assert_eq!(recent, ["King's Gambit", KIESERITZKY]);

    // A page made afresh, as after a restart, lists them and opens one.
    openings.remake();
    assert!(openings.shows("recent-King's Gambit"));
    openings.click(format!("recent-{KIESERITZKY}"));
    assert_eq!(
        openings.label("opening-title").as_deref(),
        Some(KIESERITZKY)
    );
}

/// Regression: every opening that ever passed through Recent kept its preview board for the
/// session. Only the popular cards and the recent ones shown keep theirs, and those stay from
/// one frame to the next.
#[gpui_kit::test]
fn openings_that_leave_recent_let_their_preview_go(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    let lines = [
        "e2e4 e7e5 f2f4",
        "e2e4 e7e5 f2f4 e5f4",
        "e2e4 g7g6",
        "e2e4 b7b6",
        "e2e4 d7d6",
        "e2e4 e7e5 b1c3",
        "f2f4",
        "b2b3",
        "g2g3",
        "e2e4 g8f6",
    ];
    for line in lines {
        openings.set_recent(vec![choice(line)]);
        assert!(openings.shows(format!("recent-{line}")), "{line}");
    }
    let shown = openings.read(|page, _| page.kept_previews());
    assert_eq!(
        shown.len(),
        13,
        "the twelve popular openings and the one recent"
    );
    openings.update(|_, _, cx| cx.notify());
    openings.drawn(|_, _| ());
    assert_eq!(openings.read(|page, _| page.kept_previews()), shown);
}

/// Regression: a board in an opening's card was rounded on all four corners by the board's own
/// radius, which missed the card's outline on top and curved away from its text below. A card's
/// board takes the card picture's corners; a Recent row's small board stays rounded all round.
#[gpui_kit::test]
fn a_cards_board_takes_the_cards_corners(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.set_recent(vec![choice("e2e4 g8f6")]);
    assert!(openings.shows("recent-e2e4 g8f6"));
    let corners = openings.read(|page, cx| page.preview_corners(cx));
    assert!(
        corners.iter().any(|(in_card, _)| *in_card),
        "a card's board"
    );
    assert!(
        corners.iter().any(|(in_card, _)| !*in_card),
        "a Recent board"
    );
    for (in_card, corners) in corners {
        if in_card {
            assert_eq!(corners, crate::widgets::card_picture_corners());
        } else {
            assert_eq!(
                corners,
                gpui_kit::Corners::all(crate::theme::radii::BOX - gpui_kit::px(7.))
            );
        }
    }
}

/// Train opens Practice on the line, from a popular card or the line shown; Train with
/// puzzles opens Puzzles on the opening; Analyse puts the line on the analysis board. None
/// names the other page's crate: each is a link the shell follows.
#[gpui_kit::test]
fn a_line_is_trained_analysed_and_drilled_with_puzzles(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.reveal("train-Sicilian Defense");
    openings.click("train-Sicilian Defense");
    openings.open_kieseritzky();
    openings.click(("opening-move", 2usize));
    openings.click("train-line");
    openings.click("train-puzzles");
    openings.click("analyse-line");
    let line = |moves: &[&str]| moves.iter().map(|uci| uci.to_string()).collect::<Vec<_>>();
    assert_eq!(
        openings.followed(),
        [
            format!(
                "Practice:{:?}",
                Link::TrainOpening(OpeningChoice {
                    name: "Sicilian Defense".into(),
                    moves: line(&["e2e4", "c7c5"]),
                })
            ),
            format!(
                "Practice:{:?}",
                Link::TrainOpening(OpeningChoice {
                    name: "King's Gambit".into(),
                    moves: line(&KIESERITZKY_LINE[..3]),
                })
            ),
            format!("Puzzles:{:?}", Link::OpeningPuzzles("King's Gambit".into())),
        ]
    );
    assert_eq!(*openings.board.0.borrow(), [line(&KIESERITZKY_LINE[..3])]);
}

/// An open line's actions are what its buttons offer, in their order, and Quick Pick runs them
/// as the buttons do; the browser offers none. The starting position has no name to train
/// puzzles on.
#[gpui_kit::test]
fn an_open_lines_actions_are_its_buttons(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    let actions = |openings: &mut Openings| openings.read(|page, cx| page.actions(cx));
    assert_eq!(actions(&mut openings), []);
    openings.open_kieseritzky();
    assert_eq!(
        actions(&mut openings),
        [
            Action::Train,
            Action::Analyse,
            Action::Puzzles,
            Action::Flip,
            Action::AllOpenings
        ]
    );
    let page = openings.page.clone();
    openings
        .app
        .cx()
        .update_window(openings.window.into(), |_, window, cx| {
            <OpeningsPage as kchess_ui_nav::page::PageView>::act(&page, Action::Puzzles, window, cx)
        })
        .expect("the window");
    assert_eq!(
        openings.followed(),
        [format!(
            "Puzzles:{:?}",
            Link::OpeningPuzzles(KIESERITZKY.into())
        )]
    );
    openings.update(|page, window, cx| page.show_line(Some(Vec::new()), window, cx));
    assert_eq!(
        actions(&mut openings),
        [Action::Analyse, Action::Flip, Action::AllOpenings]
    );
    assert_eq!(
        openings.label("opening-title").as_deref(),
        Some("Starting position")
    );
}

/// A line opened from the search takes the keys at once: Escape goes back to all openings.
/// The board turns with its button, and the sidebar's Openings is the browser again.
#[gpui_kit::test]
fn escape_and_the_sidebar_go_back_to_all_openings(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.open_kieseritzky();
    openings.click("openings-flip");
    assert_eq!(openings.read(|page, _| page.orientation), Color::Black);
    openings.press("escape");
    assert!(!openings.shows("opening-title"));

    openings.update(|page, window, cx| {
        page.show_line(Some(vec!["d2d4".into(), "d7d5".into()]), window, cx)
    });
    assert!(openings.shows("opening-title"));
    openings.shown();
    assert!(!openings.shows("opening-title"));
}

/// The description and the popularity come from the web: when either lookup fails the line
/// is shown without it, and a later line is described again. With an account, a failed
/// explorer lookup offers Try again, which asks again.
#[gpui_kit::test]
fn a_line_whose_lookups_fail_is_shown_without_them(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings
        .script
        .fail::<calls::OpeningDescription>("Wikibooks is unreachable.")
        .fail::<calls::OpeningPopularity>("Lichess is unreachable.")
        .fail::<calls::PositionLookup>("Lichess is unreachable.");
    openings.app.with_window(|_, cx| {
        let settings = kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core;
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.data = Some(kchess_contracts::types::AppData {
                settings,
                accounts: vec![kchess_contracts::types::Account {
                    username: "alice".into(),
                    connected: true,
                    last_synced_at: None,
                    synced_play_time: None,
                    game_alerts: true,
                }],
                game_count: 0,
            });
            cx.notify();
        });
    });
    openings.open_kieseritzky();
    assert!(openings.shows(("opening-move", 8usize)));
    assert!(!openings.shows("description-more"));
    assert_eq!(openings.read(|page, _| page.popularity_months), 0);
    // The explorer looks the position up once the moves stop coming.
    openings.wait(std::time::Duration::from_secs(1));
    assert!(openings.shows("explorer-retry"));
    let looked = openings.script.count::<calls::PositionLookup>();
    assert!(looked > 0);
    openings.click("explorer-retry");
    assert!(openings.script.count::<calls::PositionLookup>() > looked);

    // Less than a year of popularity is not charted.
    openings
        .script
        .answer::<calls::OpeningDescription>(Some(description()))
        .answer::<calls::OpeningPopularity>(year()[..6].to_vec());
    openings.click(("opening-move", 2usize));
    assert!(openings.shows("description-more"));
    assert_eq!(openings.read(|page, _| page.popularity_months), 0);
}

impl Openings {
    /// A page made afresh in a window of its own, as after a restart, reading the same
    /// preferences, in the shell in place of the first.
    fn remake(&mut self) {
        let (window, page) = self.app.with_window(|_, cx| {
            let (window, page) = gpui_kit::open_window(Default::default(), cx, |window, cx| {
                cx.new(|cx| OpeningsPage::new(window, cx))
            })
            .expect("a window");
            let window = window
                .downcast::<gpui_kit::base::Root>()
                .expect("the window's root");
            (window, page)
        });
        self.shell = Rc::new(OnlyPage::of(page.clone()));
        let shell = self.shell.clone();
        self.app
            .with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell)));
        self.window = window;
        self.page = page;
        self.shown();
    }
}
