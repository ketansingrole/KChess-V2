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
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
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
    assert_eq!(category("cursed-win", false), "cursed win");
    assert_eq!(category("win", true), "loss");
    assert_eq!(category("cursed-win", true), "blessed loss");
    assert_eq!(category("blessed-loss", true), "cursed win");
    assert_eq!(category("draw", true), "draw");
}

#[test]
fn filters_toggle_and_names_are_checked() {
    assert_eq!(toggled(&[1, 2], &2), vec![1]);
    assert_eq!(toggled(&[1], &2), vec![1, 2]);
    assert!(is_username("DrNykterstein"));
    assert!(!is_username("a"));
    assert!(!is_username("no spaces"));
}

/// What the explorer asked of the other pages: the games put on the analysis board, by their
/// PGN, and the links followed.
#[derive(Default)]
struct Asked {
    opened: RefCell<Vec<String>>,
    followed: RefCell<Vec<Link>>,
}

struct Board(Rc<Asked>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        if let Open::Pgn {
            pgn, unreadable, ..
        } = open
        {
            assert!(unreadable, "an unreadable game says so");
            self.0.opened.borrow_mut().push(pgn);
        }
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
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
    let asked = Rc::new(Asked::default());
    let explorer = app.with_window(|window, cx| {
        cx.set_global(Analysis(Rc::new(Board(asked.clone()))));
        cx.set_global(Navigator(Rc::new(Pages(asked.clone()))));
        cx.new(|cx| PositionExplorer::new(Layout::List, window, cx))
    });
    (explorer, asked)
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
    assert_eq!(*asked.opened.borrow(), ["[Site \"gameB\"] *"]);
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
