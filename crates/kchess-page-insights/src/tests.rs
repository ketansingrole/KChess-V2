//! The page over a scripted core, and the figures it works out from a report.

use crate::figures::{balance, best_and_weakest, blunder_rate, by_clock, by_time, seconds};
use crate::{InsightsPage, Link};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, Entity, WindowHandle};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, DatabaseInfo, DatabaseSource, EndgameRecord, EndgameReport, GameDbStatus,
    GameDbStructure, InsightsReport, MissedTactic, ProfileArea, StructureRecord, StructureReport,
    TacticRecord, TacticsReport,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::testing::OnlyPage;
use std::rc::Rc;

/// The page in a window of its own, tall enough to show every breakdown, in a shell holding
/// only it, over a scripted core whose one account, alice, has `report` as her games' report,
/// and whose own games are the database `own`.
fn open(
    cx: &mut gpui_kit::TestAppContext,
    report: InsightsReport,
) -> (
    Started,
    Script,
    WindowHandle<InsightsPage>,
    Entity<InsightsPage>,
    Rc<OnlyPage>,
) {
    let (mut app, script) = Started::scripted(cx);
    let settings = kchess_contracts::defaults::default_settings()
        .expect("the default settings")
        .core;
    script
        .answer::<calls::LoadData>(AppData {
            settings,
            accounts: vec![Account {
                username: "alice".into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            }],
            game_count: 0,
        })
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![DatabaseInfo {
                id: "own".into(),
                name: "Your games".into(),
                source: DatabaseSource::Own,
                games: 1,
                bytes: 0,
                updated_at: 0,
                index_depth: 0,
                attribution: None,
                player: None,
                lichess_rating: None,
            }],
            busy: false,
        })
        .answer::<calls::Insights>(report);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        script.changed_elsewhere(cx, vec![ProfileArea::GameDb]);
    });
    app.cx().run_until_parked();
    let (window, page) = app.with_window(|_, cx| {
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let window = cx
            .open_window(options, |window, cx| {
                cx.new(|cx| InsightsPage::new(window, cx))
            })
            .expect("a window");
        let page = window.update(cx, |_, _, cx| cx.entity()).expect("the page");
        (window, page)
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx().run_until_parked();
    (app, script, window, page, shell)
}

fn drawn<R>(
    app: &mut Started,
    window: WindowHandle<InsightsPage>,
    read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
) -> R {
    app.cx().run_until_parked();
    app.cx()
        .update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            read(window, cx)
        })
        .expect("the window")
}

fn click(
    app: &mut Started,
    window: WindowHandle<InsightsPage>,
    id: impl Into<gpui_kit::ElementId>,
) {
    let id = id.into();
    drawn(app, window, |window, cx| window.click(id, cx));
    app.cx().run_until_parked();
}

/// A report with a game of every kind the breakdowns open: a tactic missed, an endgame win
/// let go and a pawn structure.
fn report() -> InsightsReport {
    let one = games(1, 0, 0);
    InsightsReport {
        account: "alice".into(),
        total: 1,
        record: one,
        tactics: Some(TacticsReport {
            games: 1,
            kinds: vec![TacticRecord {
                tactic: MissedTactic::MissedFork,
                moves: 1,
                record: one,
            }],
        }),
        endgames: Some(EndgameReport {
            tables: true,
            games: 1,
            won: vec![EndgameRecord {
                material: "KR vs K".into(),
                record: one,
                let_go: vec!["8/8/8/8/8/8/8/KR5k w - - 0 1".into()],
            }],
            drawn: Vec::new(),
        }),
        structures: Some(StructureReport {
            games: 1,
            yours: vec![StructureRecord {
                structure: GameDbStructure::Carlsbad,
                record: one,
            }],
            theirs: Vec::new(),
        }),
        ..Default::default()
    }
}

/// Each breakdown that opens something follows a link to the page that shows it, without
/// naming that page's crate: a tactic to Your mistakes, an endgame let go to Your endgames, a
/// pawn structure to its games in Your games.
#[gpui_kit::test]
fn the_breakdowns_open_their_positions_and_games_on_other_pages(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script, window, page, shell) = open(cx, report());
    assert!(app.with_window(|_, cx| page.read(cx).settled()));
    assert_eq!(script.calls::<calls::Insights>().len(), 1);
    let shown = drawn(&mut app, window, |window, _| {
        (
            window.try_find_by_label("Forks missed: once").is_some(),
            window.try_find_by_label("KR vs K: 1 let go").is_some(),
            window.try_find_by_label("Carlsbad").is_some(),
        )
    });
    assert_eq!(shown, (true, true, true));
    // Time use shows once games have clocks.
    let time_use = |app: &mut Started| {
        drawn(app, window, |window, _| {
            window
                .try_find(gpui_kit::ElementId::from("insights-time-use"))
                .is_some()
        })
    };
    assert!(!time_use(&mut app));
    app.with_window(|_, cx| {
        page.update(cx, |page, cx| {
            page.show_time_use(
                kchess_contracts::types::TimeUseReport {
                    games: 1,
                    trouble: games(0, 0, 1),
                    spare: games(1, 0, 0),
                    clock_at: vec![kchess_contracts::types::ClockAt {
                        at_move: 20,
                        games: 1,
                        player: 41.6,
                        opponent: 55.,
                    }],
                    blunders: Some(kchess_contracts::types::BlundersByTime {
                        games: 1,
                        short: Blunders {
                            moves: 40,
                            blunders: 3,
                        },
                        spare: Blunders {
                            moves: 200,
                            blunders: 2,
                        },
                    }),
                    ..Default::default()
                },
                cx,
            )
        })
    });
    assert!(time_use(&mut app));
    click(&mut app, window, ("insights-tactic", 0usize));
    click(&mut app, window, ("insights-endgame-won", 0usize));
    click(&mut app, window, ("insights-structure-yours", 0usize));
    let opened = shell.opened.borrow().clone();
    let query = app.with_window(|_, cx| page.read(cx).query(cx));
    assert_eq!(
        opened,
        [
            format!(
                "Practice:{:?}",
                Link::PractiseTactic {
                    query,
                    tactic: MissedTactic::MissedFork
                }
            ),
            format!(
                "Practice:{:?}",
                Link::YourEndgames(vec!["8/8/8/8/8/8/8/KR5k w - - 0 1".into()])
            ),
            format!(
                "Database:{:?}",
                Link::GamesWithStructure {
                    database: "own".into(),
                    player: "alice".into(),
                    structure: GameDbStructure::Carlsbad,
                }
            ),
        ]
    );
}

/// No game matches the filters: History, where more are synced, is a link away.
#[gpui_kit::test]
fn no_match_leads_to_history(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script, window, _page, shell) = open(cx, InsightsReport::default());
    click(&mut app, window, "insights-history");
    assert_eq!(*shell.opened.borrow(), ["History:LichessGames"]);
}

/// The Variant choice shows only once the report names a variant played, and choosing one
/// filters the report to that variant's games alone.
#[gpui_kit::test]
fn a_variant_is_offered_once_played_and_filters_when_chosen(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script, window, page, _shell) = open(cx, report());
    let offered = |app: &mut Started| {
        drawn(app, window, |window, _| {
            window.try_find_by_label("Variant").is_some()
        })
    };
    assert!(!offered(&mut app));
    app.with_window(|_, cx| {
        page.update(cx, |page, cx| page.show_report_variants(&["chess960"], cx))
    });
    app.cx().run_until_parked();
    assert!(offered(&mut app));
    assert_eq!(
        app.with_window(|_, cx| page.read(cx).query(cx)).variant,
        None,
        "standard chess until a variant is chosen"
    );
    app.cx()
        .update_window(window.into(), |_, window, cx| {
            page.update(cx, |page, cx| page.choose_variant("chess960", window, cx))
        })
        .expect("the window");
    app.cx().run_until_parked();
    assert_eq!(
        app.with_window(|_, cx| page.read(cx).query(cx)).variant,
        Some(kchess_domain::variant::Variant::Chess960)
    );
}

/// A report that fails shows why, with a way to ask again.
#[gpui_kit::test]
fn a_failed_report_shows_why_and_asks_again(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script, window, page, _shell) = open(cx, report());
    script.fail::<calls::Insights>("The games could not be read.");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.load(cx)));
    app.cx().run_until_parked();
    assert_eq!(
        app.with_window(|_, cx| page.read(cx).error().map(str::to_string)),
        Some("The games could not be read.".into())
    );
    script.answer::<calls::Insights>(report());
    click(&mut app, window, "insights-retry");
    assert!(app.with_window(|_, cx| page.read(cx).error().is_none()));
    assert_eq!(script.calls::<calls::Insights>().len(), 3);
}

/// Signing out while an account's report loaded kept the request current: the report then
/// landed under no account, and the page kept loading until it did.
#[gpui_kit::test]
fn a_report_for_an_account_that_is_gone_does_not_land(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = Started::scripted(cx);
    let (loading, stale) = app.with_window(|window, cx| {
        let page = cx.new(|cx| InsightsPage::new(window, cx));
        page.update(cx, |page, cx| {
            page.account = "Alice".into();
            page.load(cx);
            let asked = page.loading.current();
            page.account.clear();
            page.load(cx);
            (page.loading.busy(), page.loading.is_current(asked))
        })
    });
    assert!(!loading && !stale);
}

use kchess_contracts::types::{Blunders, GameRecord, OpeningRecord};

fn games(win: i64, draw: i64, loss: i64) -> GameRecord {
    GameRecord {
        total: win + draw + loss,
        win,
        loss,
        draw,
    }
}

/// The columns put colour, speed and opponent rating first; length and day next;
/// time of day and endings last.
#[test]
fn sections_balance_into_columns_as_css_does() {
    let rows = [2., 6., 5., 4., 7., 6., 9.];
    let heights: Vec<f32> = rows.iter().map(|rows| 70. + rows * 34. + 16.).collect();
    assert_eq!(balance(&heights, 3), vec![0, 3, 5]);
    assert_eq!(balance(&heights, 1), vec![0]);
}

#[test]
fn hours_group_into_four_hour_blocks() {
    let mut hours = vec![GameRecord::default(); 24];
    hours[1] = games(2, 1, 0);
    hours[3] = games(1, 0, 4);
    let blocks = by_time(&hours);
    assert_eq!(blocks.len(), 6);
    assert_eq!(blocks[0], ("00:00–04:00".to_string(), (3., 1., 4.)));
    assert_eq!(blocks[5].0, "20:00–24:00");
}

#[test]
fn the_best_and_weakest_need_five_games() {
    let opening = |name: &str, win: i64, total: i64| OpeningRecord {
        name: name.into(),
        record: games(win, 0, total - win),
        as_white: 0,
    };
    let openings = [
        opening("Sicilian", 8, 10),
        opening("French", 1, 6),
        opening("Rare", 3, 3),
    ];
    assert_eq!(
        best_and_weakest(&openings),
        Some(("Sicilian".into(), "French".into()))
    );
    assert_eq!(best_and_weakest(&openings[..1]), None);
}

#[test]
fn clock_figures_read_as_words() {
    assert!(by_clock(None).is_empty());
    let time = kchess_contracts::types::TimeUseReport {
        trouble: games(1, 0, 2),
        ..Default::default()
    };
    assert_eq!(
        by_clock(Some(&time)),
        vec![("Short of time".to_string(), (1., 0., 2.))],
        "a side with no games is left out"
    );
    assert_eq!(seconds(4.25), "4.2 s");
    assert_eq!(seconds(65.), "1 min 5 s");
    let rate = |moves, blunders| blunder_rate(&Blunders { moves, blunders });
    assert_eq!(rate(50, 2), Some(4.));
    assert_eq!(rate(0, 0), None);
}
