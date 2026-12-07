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

/// Choosing the player database with no name yet left a lookup for the other database
/// current: its answer then showed under the player tab, and the spinner stayed on until it.
#[gpui_kit::test]
fn a_lookup_for_another_database_does_not_land_on_the_player_tab(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut app, _script) = Started::scripted(cx);
    let (busy, stale) = app.with_window(|window, cx| {
        let explorer = cx.new(|cx| PositionExplorer::new(Layout::List, window, cx));
        explorer.update(cx, |explorer, cx| {
            explorer.lookup(Some(PositionLookupKind::Masters), false, None, cx);
            let asked = explorer.epoch.current();
            explorer.lookup(Some(PositionLookupKind::Player), false, None, cx);
            (explorer.busy, explorer.epoch.is_current(asked))
        })
    });
    assert!(!busy && !stale);
}

/// A lookup refused while help was held back is made again once help is lent, told by the
/// refusal's kind (`kchess_ui_board::live_game::Refused`). Judged by seeing help switch off and on,
/// the explorer missed both switches when they came in one notification, or while the lookup was
/// on its way, and kept Try again (Linux and Windows CI,
/// `the_explorer_offers_connect_lichess_and_looks_up_once_connected`).
#[gpui_kit::test]
fn a_refusal_while_help_was_held_back_is_looked_up_again(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::{CoreError, ErrorKind};
    fn answer(
        explorer: &mut PositionExplorer,
        cause: CoreError,
        cx: &mut gpui_kit::Context<PositionExplorer>,
    ) {
        let answer: Result<(), CoreError> = Err(cause);
        explorer.refused.answered(
            &answer,
            |explorer| &mut explorer.refused,
            PositionExplorer::look_again,
            cx,
        );
    }
    let (mut app, _script) = Started::scripted(cx);
    app.wait_for_engine_help();
    // Refused as help was lent meanwhile: no change of help is left to answer it.
    let (explorer, asked) = app.with_window(|window, cx| {
        let explorer = cx.new(|cx| PositionExplorer::new(Layout::List, window, cx));
        let asked = explorer.update(cx, |explorer, cx| {
            answer(
                explorer,
                CoreError::new("Held back.").with_kind(ErrorKind::Withheld),
                cx,
            );
            explorer.epoch.current()
        });
        (explorer, asked)
    });
    let looked_again = app.with_window(|_, cx| !explorer.read(cx).epoch.is_current(asked));
    assert!(looked_again, "no lookup made again");

    // Any other failure waits for Try again.
    let asked = app.with_window(|_, cx| {
        explorer.update(cx, |explorer, cx| {
            answer(explorer, CoreError::new("Lookup failed."), cx);
            explorer.epoch.current()
        })
    });
    assert!(app.with_window(|_, cx| explorer.read(cx).epoch.is_current(asked)));
}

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

#[test]
fn options_leave_out_what_is_not_set() {
    let mut prefs = Prefs::default();
    assert_eq!(
        json!(prefs.options()),
        json!({ "speeds": ["blitz", "rapid", "classical"], "ratings": [] })
    );
    prefs.kind = PositionLookupKind::Masters;
    prefs.since = "2019-05".into();
    assert_eq!(json!(prefs.options()), json!({ "since": "2019" }));
    prefs.kind = PositionLookupKind::Tablebase;
    assert_eq!(json!(prefs.options()), json!({}));
    // A game database: its side only with a player, and a year for since.
    prefs.kind = PositionLookupKind::Database;
    prefs.database = "tata-1".into();
    prefs.db_color = Some(Color::Black);
    assert_eq!(
        json!(prefs.options()),
        json!({ "database": "tata-1", "since": "2019" })
    );
    prefs.db_player = " Carlsen ".into();
    prefs.min_elo = 2600;
    assert_eq!(
        json!(prefs.options()),
        json!({ "database": "tata-1", "player": "Carlsen", "color": "black", "since": "2019",
                "minElo": 2600 })
    );
}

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

#[test]
fn chess960_is_looked_up_as_standard_chess() {
    assert!(!variants_only(None));
    assert!(!variants_only(Some(Variant::Chess960)));
    assert!(variants_only(Some(Variant::Atomic)));
    for kind in [
        PositionLookupKind::Masters,
        PositionLookupKind::Tablebase,
        PositionLookupKind::Database,
    ] {
        assert!(answers(kind, Some(Variant::Chess960)), "{kind:?}");
        assert!(answers(kind, None), "{kind:?}");
    }
}

#[test]
fn a_variants_positions_are_answered_only_by_the_databases_that_hold_it() {
    assert!(answers(PositionLookupKind::Opening, Some(Variant::Horde)));
    assert!(answers(PositionLookupKind::Player, Some(Variant::Horde)));
    assert!(!answers(PositionLookupKind::Masters, Some(Variant::Horde)));
    assert!(!answers(PositionLookupKind::Database, Some(Variant::Horde)));
    // The tablebase has Atomic and Antichess endings, and no others.
    assert!(answers(
        PositionLookupKind::Tablebase,
        Some(Variant::Atomic)
    ));
    assert!(answers(
        PositionLookupKind::Tablebase,
        Some(Variant::Antichess)
    ));
    assert!(!answers(
        PositionLookupKind::Tablebase,
        Some(Variant::Crazyhouse)
    ));
    assert!(!holds_variant(
        PositionLookupKind::Masters,
        Variant::Chess960
    ));
}

#[test]
fn a_lookup_names_the_variant_only_where_the_database_holds_it() {
    assert_eq!(
        looked_up_variant(PositionLookupKind::Opening, Some(Variant::Crazyhouse)),
        Some(Variant::Crazyhouse)
    );
    assert_eq!(
        looked_up_variant(PositionLookupKind::Masters, Some(Variant::Chess960)),
        None
    );
    assert_eq!(looked_up_variant(PositionLookupKind::Player, None), None);
}

#[test]
fn a_game_databases_heading_names_it_and_the_player_searched_for() {
    assert_eq!(database_heading(Some("Mine".into()), "  "), "Mine");
    assert_eq!(
        database_heading(Some("Mine".into()), " Carlsen "),
        "Mine · Carlsen"
    );
    assert_eq!(database_heading(None, ""), "Game database");
}

#[test]
fn the_grid_follows_every_move_and_offers_no_tablebase() {
    assert!(Layout::Grid.always_follows() && !Layout::List.always_follows());
    assert!(!Layout::Grid.offers(PositionLookupKind::Tablebase));
    assert!(Layout::Grid.offers(PositionLookupKind::Masters));
    assert!(Layout::List.offers(PositionLookupKind::Tablebase));
}

#[test]
fn a_tablebase_result_reads_from_either_side() {
    use kchess_contracts::types::TablebaseCategory as C;
    assert_eq!(category(Some(C::CursedWin), false), "cursed win");
    assert_eq!(category(Some(C::Win), true), "loss");
    assert_eq!(category(Some(C::CursedWin), true), "blessed loss");
    assert_eq!(category(Some(C::BlessedLoss), true), "cursed win");
    assert_eq!(category(Some(C::SyzygyWin), true), "syzygy loss");
    assert_eq!(category(Some(C::MaybeLoss), true), "maybe win");
    assert_eq!(category(Some(C::Draw), true), "draw");
    assert_eq!(category(Some(C::Unknown), true), "unknown");
    assert_eq!(category(None, false), "");
}

#[test]
fn filters_toggle_and_names_are_checked() {
    assert_eq!(toggled(&[1, 2], &2), vec![1]);
    assert_eq!(toggled(&[1], &2), vec![1, 2]);
    assert!(is_username("DrNykterstein"));
    assert!(!is_username("a"));
    assert!(!is_username("no spaces"));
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

/// Two listed games opened one after the other open only the later, whichever PGN arrives
/// first: game A asked for, then game B, opened B and then A over it.
#[gpui_kit::test]
fn only_the_game_opened_last_reaches_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::ExportGame>(|call| Ok(format!("[Site \"{}\"] *", call.id.0)));
    let (explorer, asked) = explorer_with_pages(&mut app);
    let held = script.hold::<calls::ExportGame>();
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.open_game(listed("gameA", None), window, cx);
            explorer.open_game(listed("gameB", None), window, cx);
        })
    });
    app.cx().run_until_parked();
    held.release_one(1);
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    assert_eq!(asked.opened(), ["[Site \"gameB\"] *"]);
}

/// Two listed games guessed one after the other: only the later is guessed, whichever PGN
/// arrives first. Game A asked for, then game B, opened Guess the move on B and then on A.
#[gpui_kit::test]
fn only_the_game_guessed_last_opens(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::ExportGame>(|call| Ok(call.id.0));
    let (explorer, asked) = explorer_with_pages(&mut app);
    let held = script.hold::<calls::ExportGame>();
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.guess_game(listed("gameA", None), window, cx);
            explorer.guess_game(listed("gameB", None), window, cx);
        })
    });
    app.cx().run_until_parked();
    held.release_one(1);
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    assert_eq!(
        *asked.followed.borrow(),
        [Link::GuessMoves {
            pgn: "gameB".into(),
            side: Some(Color::White),
        }]
    );
}

/// Guessing a listed game's moves follows a link to Guess the move, as the side that won and
/// as White after a draw, without naming Practice.
#[gpui_kit::test]
fn guessing_a_game_follows_a_link_as_the_winner(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::ExportGame>(|call| Ok(call.id.0));
    let (explorer, asked) = explorer_with_pages(&mut app);
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.guess_game(listed("won", Some(Color::Black)), window, cx);
        })
    });
    app.cx().run_until_parked();
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.guess_game(listed("drawn", None), window, cx);
        })
    });
    app.cx().run_until_parked();
    assert_eq!(
        *asked.followed.borrow(),
        [
            Link::GuessMoves {
                pgn: "won".into(),
                side: Some(Color::Black),
            },
            Link::GuessMoves {
                pgn: "drawn".into(),
                side: Some(Color::White),
            },
        ]
    );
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

/// The list looks a position up in Lichess's games only when asked: its moves are listed, a move
/// chosen is played, and a recent game opens on the analysis board, known by its Lichess id.
#[gpui_kit::test]
fn lichess_moves_are_listed_and_a_move_chosen_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    assert!(panel.lookups().is_empty(), "not until asked");
    assert!(!panel.shows(("explorer-move", 0usize)));
    panel.look_up();
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Opening);
    assert_eq!(asked.fen.0, AFTER_E4);
    assert_eq!(
        panel.options(),
        json!({ "speeds": ["blitz", "rapid", "classical"], "ratings": [] })
    );
    assert_eq!(
        panel.label(("explorer-move", 0usize)).as_deref(),
        Some("Play c5")
    );
    assert_eq!(
        panel.label(("explorer-move", 1usize)).as_deref(),
        Some("Play e5")
    );
    assert_eq!(panel.heading(), "Lichess games");
    panel.click(("explorer-move", 1usize));
    assert_eq!(panel.played(), ["e7e5"]);

    // Lichess's games are recent ones: opened by their id, and not guessed through.
    assert!(!panel.shows(("explorer-guess", 0usize)));
    panel.click(("explorer-game", 0usize));
    assert_eq!(panel.asked.opened(), ["lichess lichess1"]);
    assert_eq!(panel.asked.origins(), [Some("lichess1".to_string())]);
}

/// Another position shown on the list clears the moves of the last one, and looks nothing up
/// until asked.
#[gpui_kit::test]
fn another_position_clears_the_moves_until_looked_up(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.look_up();
    assert!(panel.shows(("explorer-move", 0usize)));
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert!(!panel.shows(("explorer-move", 0usize)));
    assert_eq!(panel.lookups().len(), 1);
    panel.look_up();
    assert_eq!(panel.looked_up().fen.0, STANDARD_FEN);
}

/// Masters' games take no filters; their top games open without a Lichess id, and can be
/// guessed through as the side that won.
#[gpui_kit::test]
fn masters_games_open_and_are_guessed_as_the_winner(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    assert!(panel.shows("explorer-filters"));
    assert_eq!(
        panel.kinds(),
        ["Lichess", "Masters", "Player", "Database", "Tablebase"]
    );
    panel.choose_kind("Masters");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Masters);
    assert_eq!(panel.options(), json!({}));
    assert_eq!(panel.stored().kind, PositionLookupKind::Masters);
    assert_eq!(panel.selected(("explorer-kind", 1usize)), Some(true));
    assert!(!panel.shows("explorer-filters"), "no filters to set");
    assert_eq!(panel.heading(), "Master games (over the board)");

    panel.click(("explorer-game", 0usize));
    assert_eq!(panel.asked.opened(), ["master master1"]);
    assert_eq!(panel.asked.origins(), [None]);
    assert_eq!(panel.script.count::<calls::ExportGame>(), 0);

    panel.click(("explorer-guess", 0usize));
    let guess = Link::GuessMoves {
        pgn: "master master1".into(),
        side: Some(Color::Black),
    };
    assert_eq!(panel.opened(), [format!("Practice:{guess:?}")]);
}

/// A player's games need their name: until one is typed nothing is looked up, and Enter looks
/// it up with the side they played.
#[gpui_kit::test]
fn a_players_games_are_looked_up_once_named(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Player");
    assert!(panel.lookups().is_empty(), "no name to look up");
    assert_eq!(panel.disabled("explorer-lookup"), Some(true));
    // Choosing the tab put the keys in the name's field.
    panel.type_text("DrNykterstein");
    assert_eq!(panel.stored().player, "DrNykterstein");
    assert!(panel.lookups().is_empty(), "not while typing");
    panel.press("enter");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Player);
    assert_eq!(
        panel.options(),
        json!({ "player": "DrNykterstein", "color": "white",
                "speeds": ["blitz", "rapid", "classical"] })
    );
    assert_eq!(panel.heading(), "Games of DrNykterstein as white");

    panel.click_label("as Black");
    assert_eq!(panel.stored().color, Color::Black);
    panel.look_up();
    assert_eq!(panel.options()["color"], "black");
    assert_eq!(panel.heading(), "Games of DrNykterstein as black");
}

/// The heading names the player and side the moves shown were looked up for: another side
/// chosen, or another name typed, reads as it did until looked up again. It named what was
/// chosen since, over the moves of the side before.
#[gpui_kit::test]
fn the_heading_names_the_player_looked_up_not_the_one_typed(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        kind: PositionLookupKind::Player,
        player: "DrNykterstein".into(),
        ..Prefs::default()
    };
    let mut panel = panel(cx, Layout::List, prefs, Vec::new(), &[]);
    panel.look_up();
    assert_eq!(panel.heading(), "Games of DrNykterstein as white");
    panel.click_label("as Black");
    // The tab's pill and the name's field are both "Player": the field is given the keys.
    panel.on_page(|host, window, cx| {
        let field = host.explorer.read(cx).player.clone();
        field.update(cx, |field, cx| field.focus(window, cx));
    });
    panel.press("secondary-a");
    panel.type_text("Hikaru");
    assert_eq!(panel.heading(), "Games of DrNykterstein as white");
    panel.look_up();
    assert_eq!(panel.heading(), "Games of Hikaru as black");
}

/// The connected accounts are offered as players, the first one already chosen.
#[gpui_kit::test]
fn the_connected_accounts_are_offered_as_players(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::List,
        kind_prefs(PositionLookupKind::Player),
        Vec::new(),
        &["alice", "bob"],
    );
    assert_eq!(panel.stored().player, "alice");
    assert_eq!(panel.typed(|explorer| explorer.player.clone()), "alice");
    assert_eq!(
        panel.label(("explorer-account", 0usize)).as_deref(),
        Some("bob")
    );
    assert!(
        !panel.shows(("explorer-account", 1usize)),
        "alice is chosen"
    );
    panel.click(("explorer-account", 0usize));
    assert_eq!(panel.stored().player, "bob");
    assert_eq!(panel.typed(|explorer| explorer.player.clone()), "bob");
    panel.look_up();
    assert_eq!(panel.options()["player"], "bob");
}

/// Lichess's filters are kept as they are set, and the list's next lookup sends them.
#[gpui_kit::test]
fn lichess_filters_are_kept_and_sent_with_the_next_lookup(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    assert!(!panel.shows_label("Blitz"));
    panel.click("explorer-filters");
    panel.click_label("Blitz");
    panel.click_label("Bullet");
    panel.click_label("2000");
    panel.click_label("Since");
    panel.type_text("2020-01");
    assert!(panel.lookups().is_empty(), "the list waits to be asked");
    let stored = panel.stored();
    assert_eq!(
        stored.speeds,
        [Speed::Rapid, Speed::Classical, Speed::Bullet]
    );
    assert_eq!(stored.ratings, [2000.]);
    assert_eq!(stored.since, "2020-01");
    panel.look_up();
    assert_eq!(
        panel.options(),
        json!({ "speeds": ["rapid", "classical", "bullet"], "ratings": [2000],
                "since": "2020-01" })
    );
    panel.click_label("2000");
    assert!(panel.stored().ratings.is_empty(), "toggled off again");
    panel.click("explorer-filters");
    assert!(!panel.shows_label("Blitz"), "the filters closed");
}

/// Follow moves looks the position up at once, then each position shown once the board
/// settles; the same position shown again is not looked up again.
#[gpui_kit::test]
fn following_moves_looks_up_each_position_once_it_settles(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.click("explorer-follow-label");
    assert!(panel.stored().follow);
    assert_eq!(panel.lookups().len(), 1, "looked up at once");
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert_eq!(
        panel.shown_kind(),
        None,
        "the last position's moves are gone"
    );
    assert_eq!(panel.lookups().len(), 1, "not until the board settles");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 2);
    assert_eq!(panel.looked_up().fen.0, STANDARD_FEN);
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 2, "shown already");

    panel.click("explorer-follow-label");
    assert!(!panel.stored().follow);
    panel.show_position(Variant::Standard, AFTER_E4, None);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 2, "no longer following");
}

/// A lookup on its way shows that it loads; one asked for after it wins, whichever answers
/// first.
#[gpui_kit::test]
fn a_lookup_on_its_way_loads_and_the_latest_one_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    let held = panel.script.hold::<calls::PositionLookup>();
    panel.look_up();
    assert!(panel.explorer(|explorer, _| explorer.busy));
    panel.choose_kind("Masters");
    assert_eq!(held.held(), 2);
    held.release_one(1);
    panel.settle();
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Masters));
    assert!(!panel.explorer(|explorer, _| explorer.busy));
    held.release_one(0);
    panel.settle();
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Masters));
}

/// A failed lookup says why, with "Lookup failed." when the core gives no reason; the list's
/// own Look up tries again, and an answer clears the failure.
#[gpui_kit::test]
fn a_failed_lookup_says_why_until_one_answers(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel
        .script
        .fail::<calls::PositionLookup>("Lichess is not answering.");
    panel.look_up();
    let failure = |panel: &mut Panel| {
        panel.explorer(|explorer, _| explorer.failure.as_ref().map(|cause| cause.message.clone()))
    };
    assert_eq!(
        failure(&mut panel).as_deref(),
        Some("Lichess is not answering.")
    );
    assert_eq!(panel.shown_kind(), None);
    assert!(!panel.explorer(|explorer, _| explorer.busy));
    assert!(
        !panel.shows("explorer-retry"),
        "the list has its own Look up"
    );
    assert!(!panel.shows("explorer-connect"));

    panel
        .script
        .on::<calls::PositionLookup>(|_| Err(CoreError::new("")));
    panel.look_up();
    assert_eq!(failure(&mut panel).as_deref(), Some("Lookup failed."));

    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(answering(&core));
    panel.look_up();
    assert_eq!(failure(&mut panel), None);
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Opening));
}

/// A lookup that needs a Lichess account offers Connect Lichess, and connecting one looks the
/// position up again.
#[gpui_kit::test]
fn a_lookup_needing_an_account_is_made_again_once_one_connects(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.script.on::<calls::PositionLookup>(|_| {
        Err(CoreError::new("Connect a Lichess account.").with_kind(ErrorKind::Login))
    });
    panel.look_up();
    assert!(panel.shows("explorer-connect"));
    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(answering(&core));
    panel.in_window(|_, cx| {
        let settings = kchess_contracts::defaults::default_settings().unwrap().core;
        crate::accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.data = Some(AppData {
                settings,
                accounts: vec![Account {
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
    assert_eq!(panel.lookups().len(), 1, "looked up again");
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Opening));
    assert!(!panel.shows("explorer-connect"));
}

/// The Database tab with no game database offers an import, and looks the position up as soon
/// as one arrives; its top games open from it, and are guessed through.
#[gpui_kit::test]
fn the_database_tab_offers_an_import_until_one_arrives(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Database");
    assert!(panel.lookups().is_empty());
    assert!(panel.shows("gamedb-import"));
    assert_eq!(panel.disabled("explorer-lookup"), Some(true));

    panel.list_databases(vec![info("tata", "Tata Steel")]);
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Database);
    assert_eq!(panel.options(), json!({ "database": "tata" }));
    assert_eq!(panel.stored().database, "tata");
    assert!(!panel.shows("gamedb-import"));
    assert!(
        !panel.shows_label("Game database"),
        "one database: no choice"
    );
    assert_eq!(panel.heading(), "Tata Steel");

    panel.click(("explorer-game", 0usize));
    assert_eq!(panel.asked.opened(), ["tata game 7"]);
    assert_eq!(panel.asked.origins(), [None]);
    panel.click(("explorer-guess", 0usize));
    assert_eq!(panel.opened().len(), 1, "guessed through");
}

/// A game database chosen, a player named, their side and the players' rating each look the
/// position up again in it: a name once the typing settles.
#[gpui_kit::test]
fn a_game_databases_filters_look_it_up_again(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::List,
        kind_prefs(PositionLookupKind::Database),
        vec![info("tata", "Tata Steel"), info("wijk", "Wijk 2023")],
        &[],
    );
    panel.look_up();
    assert_eq!(panel.options(), json!({ "database": "tata" }));

    panel.click_label("Game database");
    panel.press("down");
    panel.press("enter");
    assert_eq!(panel.options(), json!({ "database": "wijk" }));
    assert_eq!(panel.stored().database, "wijk");
    assert_eq!(panel.heading(), "Wijk 2023");

    let before = panel.lookups().len();
    assert!(
        !panel.shows_label("either side"),
        "no player to take a side"
    );
    panel.click_label("Player name");
    panel.type_text("Carlsen");
    assert_eq!(panel.lookups().len(), before, "not while typing");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(
        panel.options(),
        json!({ "database": "wijk", "player": "Carlsen" })
    );
    assert_eq!(panel.heading(), "Wijk 2023 · Carlsen");

    panel.click_label("as Black");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.options()["color"], "black");
    panel.click("explorer-filters");
    panel.click_label("2400+");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.options()["minElo"], 2400);
    let stored = panel.stored();
    assert_eq!(
        (stored.db_player.as_str(), stored.db_color, stored.min_elo),
        ("Carlsen", Some(Color::Black), 2400)
    );
}

/// A game database deleted elsewhere is replaced by the first one left, and the position is
/// looked up in that one.
#[gpui_kit::test]
fn a_database_deleted_elsewhere_is_replaced_by_the_first_left(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        kind: PositionLookupKind::Database,
        database: "wijk".into(),
        ..Prefs::default()
    };
    let mut panel = panel(
        cx,
        Layout::List,
        prefs,
        vec![info("tata", "Tata Steel"), info("wijk", "Wijk 2023")],
        &[],
    );
    panel.look_up();
    assert_eq!(panel.options(), json!({ "database": "wijk" }));
    let before = panel.lookups().len();
    panel.list_databases(vec![info("tata", "Tata Steel")]);
    assert_eq!(panel.stored().database, "tata");
    assert_eq!(panel.lookups().len(), before + 1);
    assert_eq!(panel.options(), json!({ "database": "tata" }));
    assert_eq!(panel.heading(), "Tata Steel");
}

/// A game that cannot be read opens nothing: one the core fails, and one a game database does
/// not list by number.
#[gpui_kit::test]
fn a_game_that_cannot_be_read_opens_nothing(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.look_up();
    panel
        .script
        .fail::<calls::ExportGame>("Lichess is not answering.");
    panel.click(("explorer-game", 0usize));
    panel
        .script
        .fail::<calls::ExportGame>("Lichess is not answering.");
    panel.click(("explorer-game", 0usize));
    assert!(panel.asked.opened().is_empty());
    assert_eq!(panel.script.count::<calls::ExportGame>(), 2);

    // A game database's game is known by its number.
    panel.list_databases(vec![info("tata", "Tata Steel")]);
    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(move |call| {
        core.lookups.lock().unwrap().push(call.clone());
        let mut found = answer(&call);
        found.saved.games = Some(vec![game("not-a-number", None)]);
        Ok(found)
    });
    panel.choose_kind("Database");
    panel.click(("explorer-game", 0usize));
    panel.click(("explorer-guess", 0usize));
    assert!(panel.asked.opened().is_empty());
    assert!(panel.opened().is_empty());
    assert_eq!(panel.script.count::<calls::GameDbGame>(), 0);
}

/// The tablebase says who wins with each move, and takes no filters.
#[gpui_kit::test]
fn the_tablebase_says_who_wins_with_each_move(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Tablebase");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Tablebase);
    assert_eq!(panel.options(), json!({}));
    assert!(!panel.shows("explorer-filters"));
    assert_eq!(panel.heading(), "Tablebase · win for the side to move");
    assert_eq!(
        panel.label(("explorer-move", 0usize)).as_deref(),
        Some("Play d5")
    );
    assert!(!panel.shows(("explorer-game", 0usize)), "no games");
    panel.click(("explorer-move", 0usize));
    assert_eq!(panel.played(), ["d7d5"]);
}

/// A variant's position is looked up in the databases that hold it: Lichess's in place of the
/// masters' chosen, which a standard position still uses.
#[gpui_kit::test]
fn a_variants_position_is_looked_up_where_its_games_are(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::List,
        kind_prefs(PositionLookupKind::Masters),
        Vec::new(),
        &[],
    );
    panel.show_position(Variant::Atomic, AFTER_E4, None);
    assert_eq!(panel.kinds(), ["Lichess", "Player", "Tablebase"]);
    assert_eq!(panel.selected(("explorer-kind", 0usize)), Some(true));
    panel.look_up();
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Opening);
    assert_eq!(
        asked.options.and_then(|options| options.variant),
        Some(Variant::Atomic)
    );
    assert_eq!(panel.stored().kind, PositionLookupKind::Masters, "kept");

    panel.show_position(Variant::Standard, AFTER_E4, None);
    assert_eq!(panel.kinds().len(), 5);
    assert_eq!(panel.selected(("explorer-kind", 1usize)), Some(true));
    panel.look_up();
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Masters);
    assert_eq!(asked.options.and_then(|options| options.variant), None);
}

/// The explorer's settings are the profile's: opened again, it shows the database, the player
/// and the filters as they were left, and follows moves if it did.
#[gpui_kit::test]
fn the_settings_are_kept_for_the_next_time(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Player");
    panel.type_text("DrNykterstein");
    panel.click_label("as Black");
    panel.click("explorer-follow-label");

    panel.reopen(Some(size()), |window, cx| {
        Host::new(Layout::List, window, cx)
    });
    assert_eq!(
        panel.typed(|explorer| explorer.player.clone()),
        "DrNykterstein"
    );
    let before = panel.lookups().len();
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert_eq!(panel.selected(("explorer-kind", 2usize)), Some(true));
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 1, "following moves");
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Player);
    assert_eq!(asked.fen.0, STANDARD_FEN);
    assert_eq!(panel.options()["player"], "DrNykterstein");
    assert_eq!(panel.options()["color"], "black");
}

/// The grid of boards follows its line, names each continuation's opening, offers no
/// tablebase, and looks the position up again as a filter changes.
#[gpui_kit::test]
fn the_grid_follows_its_line_and_names_each_continuation(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::Grid,
        kind_prefs(PositionLookupKind::Tablebase),
        Vec::new(),
        &[],
    );
    assert_eq!(
        panel.stored().kind,
        PositionLookupKind::Opening,
        "no tablebase"
    );
    assert_eq!(panel.kinds(), ["Lichess", "Masters", "Player", "Database"]);
    assert!(!panel.shows("explorer-lookup"), "the grid follows");
    assert!(panel.lookups().is_empty(), "not until the board settles");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 1);
    let sicilian = panel.label(("explorer-tile", 0usize)).unwrap();
    assert!(
        sicilian.starts_with("c5, ") && sicilian.contains("Sicilian"),
        "{sicilian}"
    );
    panel.click(("explorer-tile", 1usize));
    assert_eq!(panel.played(), ["e7e5"]);

    panel.click("explorer-filters");
    panel.click_label("Since");
    panel.type_text("2021-03");
    assert_eq!(panel.lookups().len(), 1, "not while typing");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 2);
    assert_eq!(panel.options()["since"], "2021-03");
}

/// The grid has no Look up of its own: a failure offers Try again.
#[gpui_kit::test]
fn a_failure_in_the_grid_offers_try_again(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(cx, Layout::Grid, Prefs::default(), Vec::new(), &[]);
    panel
        .script
        .fail::<calls::PositionLookup>("Lichess is not answering.");
    panel.wait(FOLLOW_DELAY);
    assert!(panel.shows("explorer-retry"));
    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(answering(&core));
    panel.click("explorer-retry");
    assert!(!panel.shows("explorer-retry"));
    assert!(panel.shows(("explorer-tile", 0usize)));
}
