use super::{
    Layout, PositionExplorer, Prefs, answers, category, database_heading, holds_variant,
    looked_up_variant, toggled, variants_only,
};
use crate::widgets::speed_label;
use gpui_kit::AppContext as _;
use kchess_contracts::types::{PositionLookupKind, Speed};
use kchess_domain::variant::Variant;
use kchess_ui_board::testing::Started;
use shakmaty::Color;

use crate::game::is_username;
use kchess_contracts::calls;
use kchess_contracts::types::ExplorerGame;
use kchess_ui_board::testing::{Opened, RecordingBoard};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::sections::Section;
use kchess_ui_nav::shell::{Navigator, Shell};
use kchess_ui_nav::swipe::Direction;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

/// A view preference holds no nulls: either side, stored as one, made every save of the
/// explorer's settings fail, which then kept an update from installing.
#[test]
fn every_side_saves_as_a_view_preference() {
    for side in [None, Some(Color::White), Some(Color::Black)] {
        let prefs = Prefs {
            db_color: side,
            ..Prefs::default()
        };
        let saved = json!(prefs);
        assert!(
            saved
                .as_object()
                .unwrap()
                .values()
                .all(|value| !value.is_null()),
            "{saved}"
        );
        let read: Prefs = serde_json::from_value(saved).unwrap();
        assert_eq!(read.db_color, side);
    }
}

/// The preference an earlier version stored reads as it did when its values are all known,
/// and saves back the same; a value this app does not know reads as the default.
#[test]
fn stored_preferences_still_load() {
    let stored = json!({
        "kind": "player",
        "speeds": ["bullet", "correspondence"],
        "ratings": [1600.0, 2000.0],
        "player": "DrNykterstein",
        "color": "black",
        "since": "2020-01",
        "follow": true,
    });
    let prefs: Prefs = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(prefs.kind, PositionLookupKind::Player);
    assert_eq!(prefs.speeds, [Speed::Bullet, Speed::Correspondence]);
    assert_eq!(prefs.color, Color::Black);
    // Saved back with the settings added since, at their defaults.
    let mut saved = stored.clone();
    for (key, value) in [
        ("database", json!("")),
        ("dbPlayer", json!("")),
        ("minElo", json!(0)),
    ] {
        saved[key] = value;
    }
    assert_eq!(json!(prefs), saved);

    let odd: Prefs = serde_json::from_value(json!({
        "kind": "lichess",
        "speeds": ["blitz", "hyperBullet"],
        "color": "green",
    }))
    .unwrap();
    assert_eq!(odd.kind, PositionLookupKind::Opening);
    assert_eq!(odd.speeds, [Speed::Blitz]);
    assert_eq!(odd.color, Color::White);
    let empty: Prefs = serde_json::from_value(json!({ "speeds": "fast" })).unwrap();
    assert_eq!(empty.speeds, Vec::<Speed>::new());
    assert_eq!(speed_label(Speed::Correspondence), "Corr");
    assert_eq!(speed_label(Speed::UltraBullet), "UltraBullet");
}

/// What the explorer asked of the other pages: the games put on the analysis board, and the
/// links followed.
struct Asked {
    board: RecordingBoard,
    followed: RefCell<Vec<Link>>,
}

impl Asked {
    /// Nothing asked yet, of an analysis board made the app's.
    fn install(cx: &mut gpui_kit::App) -> Rc<Asked> {
        Rc::new(Asked {
            board: RecordingBoard::install(cx),
            followed: RefCell::default(),
        })
    }

    /// The games put on the analysis board, by their PGN, which only a game is: each says it may
    /// be unreadable.
    fn opened(&self) -> Vec<String> {
        self.board
            .opened()
            .iter()
            .map(|opened| match opened {
                Opened::Pgn {
                    pgn,
                    unreadable: true,
                    ..
                } => pgn.clone(),
                other => panic!("an unreadable game says so: {other:?}"),
            })
            .collect()
    }

    /// Each game opened's Lichess id, which only a Lichess game is known by.
    fn origins(&self) -> Vec<Option<String>> {
        self.board
            .opened()
            .iter()
            .map(|opened| match opened {
                Opened::Pgn { lichess_id, .. } => lichess_id.clone(),
                other => panic!("not a game: {other:?}"),
            })
            .collect()
    }
}

struct Pages(Rc<Asked>);

impl Shell for Pages {
    fn open(&self, _: Page, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {}

    fn current(&self, _: &gpui_kit::App) -> Option<Page> {
        None
    }

    fn view(&self, _: Page, _: &gpui_kit::App) -> Option<gpui_kit::AnyView> {
        None
    }

    fn made(
        &self,
        _: Page,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::App,
    ) -> Option<gpui_kit::AnyView> {
        None
    }

    fn go(&self, _: Direction, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {}

    fn choose_section(&self, _: Section, _: Option<&'static str>, _: &mut gpui_kit::App) {}

    fn follow(&self, link: Link, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        self.0.followed.borrow_mut().push(link);
    }
}

fn listed(id: &str, winner: Option<Color>) -> ExplorerGame {
    ExplorerGame {
        id: id.into(),
        white: "White".into(),
        black: "Black".into(),
        winner,
        ..ExplorerGame::default()
    }
}

/// The explorer as the pages hold it, with the analysis board and the shell recording what it
/// asked of them.
fn explorer_with_pages(app: &mut Started) -> (gpui_kit::Entity<PositionExplorer>, Rc<Asked>) {
    app.with_window(|window, cx| {
        let asked = Asked::install(cx);
        cx.set_global(Navigator(Rc::new(Pages(asked.clone()))));
        let explorer = cx.new(|cx| PositionExplorer::new(Layout::List, window, cx));
        (explorer, asked)
    })
}

// The explorer in a window of its own over a scripted core, driven as a person would: the
// databases chosen, the filters set, a move chosen, a game opened, and what each looked up.

use super::{ExplorerEvent, FOLLOW_DELAY};
use crate::game::STANDARD_FEN;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, Window,
};
use kchess_contracts::types::{
    Account, AppData, DatabaseInfo, DatabaseSource, GameDbStatus, LookupMove, PositionLookup,
    ProfileArea, SavedLookup,
};
use kchess_contracts::{CoreError, ErrorKind};
use kchess_ui_board::testing::PageWindow;
use kchess_ui_nav::page::{NavGroup, PageInfo, PageView};
use std::sync::{Arc, Mutex};

/// After 1. e4: the position most tests look up.
const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

/// A page holding only the explorer, as Analysis and Openings hold it, keeping the moves it was
/// told to play.
struct Host {
    explorer: Entity<PositionExplorer>,
    played: Vec<String>,
    focus: FocusHandle,
    _played: Subscription,
}

impl Host {
    fn new(layout: Layout, window: &mut Window, cx: &mut Context<Host>) -> Host {
        let explorer = cx.new(|cx| PositionExplorer::new(layout, window, cx));
        let played = cx.subscribe(&explorer, |host, _, event: &ExplorerEvent, _| {
            let ExplorerEvent::Play(uci) = event;
            host.played.push(uci.clone());
        });
        Host {
            explorer,
            played: Vec::new(),
            focus: cx.focus_handle(),
            _played: played,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.explorer.clone())
    }
}

impl Focusable for Host {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PageView for Host {
    const INFO: PageInfo = PageInfo {
        page: kchess_ui_nav::page::Page::Analysis,
        label: "Explorer",
        short: "Explorer",
        icon: "book-open",
        group: Some(NavGroup::Train),
        keywords: "",
    };
    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Host::new(Layout::List, window, cx)
    }
}

fn info(id: &str, name: &str) -> DatabaseInfo {
    DatabaseInfo {
        id: id.into(),
        name: name.into(),
        source: DatabaseSource::Imported,
        games: 3,
        bytes: 3072,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

fn counted(uci: &str, san: &str, [white, draws, black]: [i64; 3]) -> LookupMove {
    LookupMove {
        uci: uci.into(),
        san: san.into(),
        white: Some(white),
        draws: Some(draws),
        black: Some(black),
        category: None,
        dtz: None,
    }
}

fn game(id: &str, winner: Option<Color>) -> ExplorerGame {
    ExplorerGame {
        id: id.into(),
        white: "Carlsen".into(),
        black: "Nakamura".into(),
        white_rating: Some(2850.),
        black_rating: Some(2800.),
        winner,
        year: Some(2024),
        ..ExplorerGame::default()
    }
}

/// What the core answers each lookup of `call`: two moves and a game for a database, a win and
/// its moves for the tablebase.
fn answer(call: &calls::PositionLookup) -> PositionLookup {
    let kind = call.kind;
    let tablebase = kind == PositionLookupKind::Tablebase;
    let moves = if tablebase {
        vec![LookupMove {
            category: Some(kchess_contracts::types::TablebaseCategory::Loss),
            dtz: Some(Some(-3)),
            ..counted("d7d5", "d5", [0, 0, 0])
        }]
    } else {
        vec![
            counted("c7c5", "c5", [40, 20, 40]),
            counted("e7e5", "e5", [30, 40, 30]),
        ]
    };
    let id = match kind {
        PositionLookupKind::Database => "7",
        PositionLookupKind::Masters => "master1",
        _ => "lichess1",
    };
    PositionLookup {
        saved: SavedLookup {
            kind,
            fen: call.fen.0.clone(),
            fetched_at: 0,
            total: Some(200),
            opening: None,
            category: tablebase.then_some(kchess_contracts::types::TablebaseCategory::Win),
            dtz: tablebase.then_some(Some(5)),
            games: (!tablebase).then(|| vec![game(id, Some(Color::Black))]),
            moves,
        },
        cached: false,
        stale: false,
        message: None,
    }
}

/// The core's side: the lookups asked of it, the databases it lists and the accounts it reads.
#[derive(Clone, Default)]
struct Core {
    lookups: Arc<Mutex<Vec<calls::PositionLookup>>>,
    databases: Arc<Mutex<Vec<DatabaseInfo>>>,
}

/// The core answering each lookup (`answer`), and keeping it.
fn answering(
    core: &Core,
) -> impl FnMut(calls::PositionLookup) -> Result<PositionLookup, CoreError> + Send + 'static {
    let core = core.clone();
    move |call| {
        core.lookups.lock().unwrap().push(call.clone());
        Ok(answer(&call))
    }
}

/// The explorer as a person sees it, the analysis board and the core.
struct Panel {
    driver: PageWindow<Host>,
    asked: Rc<Asked>,
    core: Core,
}

impl std::ops::Deref for Panel {
    type Target = PageWindow<Host>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

/// The explorer in `layout`, its settings stored as `prefs`, over a core listing `databases`
/// with `accounts` connected; showing the position after 1. e4, looked up in nothing yet.
fn panel(
    cx: &mut gpui_kit::TestAppContext,
    layout: Layout,
    prefs: Prefs,
    databases: Vec<DatabaseInfo>,
    accounts: &[&str],
) -> Panel {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *core.databases.lock().unwrap() = databases;
    let (asked_core, listed) = (core.clone(), core.clone());
    let settings = kchess_contracts::defaults::default_settings().unwrap().core;
    let data = AppData {
        settings,
        accounts: accounts
            .iter()
            .map(|name| Account {
                username: (*name).into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect(),
        game_count: 0,
    };
    script
        .on::<calls::PositionLookup>(answering(&asked_core))
        .on::<calls::GameDbStatus>(move |_| {
            Ok(GameDbStatus {
                databases: listed.databases.lock().unwrap().clone(),
                busy: false,
            })
        })
        .on::<calls::ExportGame>(|call| Ok(format!("lichess {}", call.id.0)))
        .on::<calls::MastersGame>(|call| Ok(format!("master {}", call.id.0)))
        .on::<calls::GameDbGame>(|call| Ok(format!("{} game {}", call.database.0, call.game.0)))
        .answer::<calls::LoadData>(data)
        .answer::<calls::SetViewPreference>(());
    let asked = app.with_window(|_, cx| {
        let asked = Asked::install(cx);
        PositionExplorer::save_prefs(cx, prefs);
        script.changed_elsewhere(cx, vec![ProfileArea::GameDb]);
        asked
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1200.));
    let driver = PageWindow::open(app, script, size, move |window, cx| {
        Host::new(layout, window, cx)
    });
    let mut panel = Panel {
        driver,
        asked,
        core,
    };
    let moves = (layout == Layout::Grid).then(|| vec!["e2e4".to_string()]);
    panel.show_position(Variant::Standard, AFTER_E4, moves);
    panel
}

fn list(cx: &mut gpui_kit::TestAppContext) -> Panel {
    panel(cx, Layout::List, Prefs::default(), Vec::new(), &[])
}

impl Panel {
    fn show_position(&mut self, variant: Variant, fen: &str, moves: Option<Vec<String>>) {
        let fen = fen.to_string();
        self.on_page(move |host, _, cx| {
            host.explorer.update(cx, |explorer, cx| {
                explorer.show(variant, &fen, moves, true, cx)
            })
        });
    }

    fn explorer<R>(&mut self, read: impl FnOnce(&PositionExplorer, &App) -> R) -> R {
        self.read_with(|host, cx| read(host.explorer.read(cx), cx))
    }

    fn lookups(&self) -> Vec<calls::PositionLookup> {
        self.core.lookups.lock().unwrap().clone()
    }

    fn looked_up(&self) -> calls::PositionLookup {
        self.lookups().last().cloned().expect("a lookup")
    }

    fn options(&self) -> serde_json::Value {
        json!(self.looked_up().options)
    }

    fn look_up(&mut self) {
        self.click("explorer-lookup");
    }

    /// The settings as the profile keeps them.
    fn stored(&mut self) -> Prefs {
        self.read_with(|_, cx| PositionExplorer::prefs(cx))
    }

    fn shown_kind(&mut self) -> Option<PositionLookupKind> {
        self.explorer(|explorer, _| explorer.result_kind())
    }

    fn heading(&mut self) -> String {
        self.explorer(|explorer, cx| {
            let result = explorer.result.clone().expect("a result");
            explorer.heading(&result, cx)
        })
    }

    fn played(&mut self) -> Vec<String> {
        self.read(|host| host.played.clone())
    }

    fn typed(&mut self, field: impl Fn(&PositionExplorer) -> Entity<InputState>) -> String {
        self.explorer(|explorer, cx| field(explorer).read(cx).value().to_string())
    }

    /// The core lists `databases` now, as after an import.
    fn list_databases(&mut self, databases: Vec<DatabaseInfo>) {
        *self.core.databases.lock().unwrap() = databases;
        let script = self.script.clone();
        self.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    }

    /// Choose the database whose pill reads `label`.
    fn choose_kind(&mut self, label: &str) {
        let index = self
            .kinds()
            .iter()
            .position(|kind| kind == label)
            .unwrap_or_else(|| panic!("a database named {label:?}"));
        self.click(("explorer-kind", index));
    }

    /// The databases offered, by their pills' names.
    fn kinds(&mut self) -> Vec<String> {
        (0..KINDS_OFFERED)
            .filter_map(|index| self.label(("explorer-kind", index)))
            .collect()
    }
}

const KINDS_OFFERED: usize = super::KINDS.len();

fn size() -> gpui_kit::Size<gpui_kit::Pixels> {
    gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1200.))
}

fn kind_prefs(kind: PositionLookupKind) -> Prefs {
    Prefs {
        kind,
        ..Prefs::default()
    }
}

