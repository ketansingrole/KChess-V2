use crate::figures::{balance, best_and_weakest, blunder_rate, by_clock, by_time, seconds};
use crate::{InsightsPage, Link};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, Entity};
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

fn open(
    cx: &mut gpui_kit::TestAppContext,
    report: InsightsReport,
) -> (
    Started,
    Script,
    gpui_kit::AnyWindowHandle,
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
    let options = app.with_window(|_, cx| {
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.)),
            cx,
        );
        gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        }
    });
    let (window, page) = app.open_window(options, |window, cx| {
        cx.new(|cx| InsightsPage::new(window, cx))
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx().run_until_parked();
    (app, script, window, page, shell)
}

fn drawn<R>(
    app: &mut Started,
    window: gpui_kit::AnyWindowHandle,
    read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
) -> R {
    app.cx().run_until_parked();
    app.cx()
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            read(window, cx)
        })
        .expect("the window")
}

fn click(app: &mut Started, window: gpui_kit::AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    drawn(app, window, |window, cx| window.click(id, cx));
    app.cx().run_until_parked();
}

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

use kchess_contracts::types::{Blunders, GameRecord, OpeningRecord};

fn games(win: i64, draw: i64, loss: i64) -> GameRecord {
    GameRecord {
        total: win + draw + loss,
        win,
        loss,
        draw,
    }
}

