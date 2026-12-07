//! Game history: finished games listed, opened and kept.

use gpui_kit::test::TestWindowExt as _;

use super::Harness;

const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

/// Play moves over the board by typing them, from wherever the app is.
fn play_over_the_board(app: &mut Harness, moves: &[&str]) {
    app.open("Over the board");
    super::local::wait_resumed(app);
    for (played, text) in moves.iter().enumerate() {
        app.click_label("Enter a chess move in SAN or UCI");
        app.type_text(text);
        app.press("enter");
        app.wait_for_moves(&moves[..=played]);
    }
}

/// Game history with the games played over the board listed.
fn board_games(app: &mut Harness) {
    app.open("Game history");
    app.click(("history-source", 1usize));
}

/// A finished game of Scholar's mate, then history over the board.
fn mate_in_history(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    play_over_the_board(&mut app, &SCHOLARS_MATE);
    board_games(&mut app);
    app
}

#[gpui_kit::test]
fn finished_games_are_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let app = mate_in_history(cx);
    let mut app = app.restart();
    board_games(&mut app);
    app.click(("history-row", 0usize));
    app.wait_for_moves(&SCHOLARS_MATE);
}

/// An open game's buttons are in Quick Pick: it opens on the analysis board from there.
#[gpui_kit::test]
fn an_open_game_is_analysed_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = mate_in_history(cx);
    app.click(("history-row", 0usize));
    app.wait_for_moves(&SCHOLARS_MATE);
    app.press("secondary-k");
    app.type_text(">");
    super::palette::wait_for_first(&mut app, "All games");
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..6usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    assert_eq!(&listed[..3], ["All games", "Export PGN", "Open analysis"]);
    app.type_text("Open analysis");
    super::palette::wait_for_first(&mut app, "Open analysis");
    app.press("enter");
    super::palette::wait_until_closed(&mut app);
    app.find("tree-e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7");
}

/// Home lists recent games only once there is one: before that the board's card starts a game.
#[gpui_kit::test]
fn home_lists_recent_games_once_there_is_one(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Home");
    app.find("home-play");
    assert!(!app.shows("home-view-all"));
    play_over_the_board(&mut app, &SCHOLARS_MATE);
    app.open("Home");
    app.find("home-view-all");
}

/// Another window left a game against the computer unfinished: the open Home offers to continue
/// it, on a board showing where it stands. It kept offering a new game until it was opened again.
#[gpui_kit::test]
fn a_game_left_in_another_window_is_continued_from_home(cx: &mut gpui_kit::TestAppContext) {
    use kchess_domain::games::Host;
    use kchess_domain::games::computer::ComputerGame;
    let mut app = Harness::start(cx);
    app.open("Home");
    app.find("home-play");
    let host = Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let session = kchess_domain::games::computer::Saved {
        moves: Some(vec!["e2e4".into(), "e7e5".into()]),
        color: Some(shakmaty::Color::White),
        level: Some("club".into()),
        ..Default::default()
    };
    let game = ComputerGame::resume(Some(session), &host).expect("the computer game");
    app.request(kchess_contracts::calls::SaveSession {
        kind: kchess_contracts::types::SessionKind::Computer,
        session: kchess_contracts::check::SessionObject(serde_json::json!(game.snapshot(host.now))),
        based_on: None,
    });
    app.changed_elsewhere(&[kchess_contracts::types::ProfileArea::Sessions]);
    app.find("home-continue");
    let fen = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::home::HomePage>(cx)
            .and_then(|home| home.read(cx).board_fen(cx))
    });
    assert_eq!(
        fen.as_deref(),
        Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
    );
}

/// Home's _Review_ is in Quick Pick: the last game opens in Game history. Home adds no Sync games
/// of its own there.
#[gpui_kit::test]
fn the_last_game_is_reviewed_from_home_in_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = mate_in_history(cx);
    app.open("Home");
    app.find("home-review");
    // The last game says which opening it was, as its row in Game history does.
    assert_eq!(
        app.find("home-opening").label(),
        Some("C20 King's Pawn Game: Wayward Queen Attack")
    );
    // Not while opening names are turned off.
    app.cx
        .update(|cx| crate::settings::change(cx, |s| s.frontend.show_opening_name = false));
    app.wait_for("the opening to go", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("home-opening").is_none()
    });
    app.cx
        .update(|cx| crate::settings::change(cx, |s| s.frontend.show_opening_name = true));
    app.press("secondary-k");
    app.type_text(">");
    super::palette::wait_for_first(&mut app, "Review last game");
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..8usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    assert!(!listed.iter().any(|label| label == "Sync games"));
    app.press("enter");
    super::palette::wait_until_closed(&mut app);
    app.wait_for_moves(&SCHOLARS_MATE);
    app.find("open-analysis");
}

/// Game history's Lichess tab is in Quick Pick from any page.
#[gpui_kit::test]
fn lichess_games_open_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("Lichess games");
    super::palette::wait_for_first(&mut app, "Lichess games");
    app.press("enter");
    super::palette::wait_until_closed(&mut app);
    assert_eq!(app.find(("history-source", 2usize)).selected(), Some(true));
}

#[gpui_kit::test]
fn a_resigned_computer_game_is_listed_with_the_computer_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Play with computer");
    super::computer::wait_playable(&mut app);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.click("resign");
    app.click("ok");
    app.find("new-game");

    app.open("Game history");
    app.find(("history-row", 0usize));
    assert!(!app.shows(("history-row", 1usize)));
    app.click(("history-row", 0usize));
    app.wait_for_moves(&["e4"]);

    // Over the board has none of it.
    app.click("all-games");
    app.click(("history-source", 1usize));
    app.find("history-play");
    assert!(!app.shows(("history-row", 0usize)));
}

/// The page keeps each game's outcome rather than asking the rules on every frame: a game saved
/// again with another result (an unfinished game finished) shows its new one at once.
#[gpui_kit::test]
fn a_game_saved_again_shows_its_new_result(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let save = |app: &mut Harness, result: &str, finished: bool| {
        let game = serde_json::json!({
            "id": "kept", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "Ann",
            "black": "Bo", "result": result, "reason": "-", "finished": finished,
            "timeControl": "-", "moves": ["e2e4"],
            "setup": { "variant": "standard", "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" },
        });
        app.cx.update(|cx| {
            let played = cx.global::<crate::played::PlayedHandle>().0.clone();
            played.update(cx, |played, cx| {
                played.save(serde_json::from_value(game).expect("a played game"), cx)
            });
        });
    };
    save(&mut app, "*", false);
    board_games(&mut app);
    app.find(("history-row", 0usize));
    // Nothing won by White yet: that filter leads nowhere.
    app.click(("history-filter", 1usize));
    assert_eq!(app.find(("history-filter", 1usize)).selected(), Some(false));
    save(&mut app, "1-0", true);
    app.wait_for("White's win to be counted", |window, _| {
        window
            .try_find(("history-filter", 1usize))
            .is_some_and(|filter| filter.disabled() != Some(true))
    });
    app.click(("history-filter", 1usize));
    assert_eq!(app.find(("history-filter", 1usize)).selected(), Some(true));
    app.find(("history-row", 0usize));
}

/// A Crazyhouse game in the history shows what each side held in its pocket at the move looked
/// at, and opens on the analysis board in Crazyhouse.
#[gpui_kit::test]
fn a_crazyhouse_game_shows_its_pockets(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    let mut app = Harness::start(cx);
    app.open("Over the board");
    super::local::wait_resumed(&mut app);
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
            let setup = kchess_domain::variant::Setup {
                variant: kchess_domain::variant::Variant::Crazyhouse,
                fen: fen.into(),
            };
            local.replace_game(setup, None, window, cx);
        });
    });
    let moves = ["e4", "d5", "exd5", "Qxd5"];
    for (played, text) in moves.iter().enumerate() {
        app.click_label("Enter a chess move in SAN or UCI");
        app.type_text(text);
        app.press("enter");
        app.wait_for_moves(&moves[..=played]);
    }
    app.click("local-resign");
    app.click("ok");
    board_games(&mut app);
    app.click(("history-row", 0usize));
    app.wait_for_moves(&moves);
    let held = |app: &mut Harness, id: &'static str| app.find(id).label().map(str::to_string);
    assert!(held(&mut app, "pocket-White-Pawn").is_some_and(|label| label.ends_with(": 1")));
    assert!(held(&mut app, "pocket-Black-Pawn").is_some_and(|label| label.ends_with(": 1")));
    // Before Black took back, only White held a pawn.
    app.click(("move", 2usize));
    assert!(held(&mut app, "pocket-Black-Pawn").is_some_and(|label| label.ends_with(": 0")));
    // The analysis board takes the game in Crazyhouse.
    app.click("open-analysis");
    app.find("tree-e2e4 d7d5 e4d5 d8d5");
}

/// Insights opened while a new account's first sync still runs show its games once the sync ends,
/// and ask again only then, not on every change to the accounts. Windows CI once opened the page
/// before the showcase games landed, and its report stayed at no games
/// (`insights_show_time_use_once_games_have_clocks` timed out waiting for the first report).
#[gpui_kit::test]
fn insights_read_again_when_a_sync_ends(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::insights::InsightsPage;
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Showcase", false, |session| {
        session.showcase = true;
        session.hold_games = true;
    });
    app.open("Insights");
    let page = |app: &mut Harness| {
        app.cx
            .update(|cx| crate::shell::view::<InsightsPage>(cx))
            .expect("the Insights page")
    };
    app.wait_for("the report before the games", |_, cx| {
        crate::shell::view::<InsightsPage>(cx).is_some_and(|page| page.read(cx).loaded())
    });
    let insights = page(&mut app);
    assert!(
        app.cx
            .update(|cx| crate::accounts::handle(cx).read(cx).syncing())
    );
    assert_eq!(
        app.cx.update(|cx| insights.read(cx).report_total()),
        Some(0.),
        "no games while the sync runs"
    );
    // Loaded, but not settled: the sync's end replaces this report, and with it anything a test
    // showed in it (the app's test of the Variant choice, now `kchess-page-insights`' own, Windows,
    // 2026-11-19).
    assert!(!app.cx.update(|cx| insights.read(cx).settled()));

    // The accounts change while the sync still runs: nothing new to report.
    let asked = app.cx.update(|cx| insights.read(cx).requests());
    app.cx
        .update(|cx| crate::accounts::handle(cx).update(cx, |_, cx| cx.notify()));
    app.cx.run_until_parked();
    assert_eq!(app.cx.update(|cx| insights.read(cx).requests()), asked);

    lichess.lock().hold_games = false;
    app.wait_for("the synced games' report", |_, cx| {
        insights
            .read(cx)
            .report_total()
            .is_some_and(|total| total > 0.)
    });
    assert!(app.cx.update(|cx| insights.read(cx).settled()));
}

/// Insights show time use only for games with clocks: the results short of time, the clock
/// against the opponent's, blunders short of time and time by phase.
#[gpui_kit::test]
fn insights_show_time_use_once_games_have_clocks(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::insights::InsightsPage;
    use gpui_kit::test::TestWindowExt as _;
    let (mut app, _lichess) = Harness::signed_in_showcase(cx);
    app.open("Insights");
    app.wait_for("the first report", |_, cx| {
        crate::shell::view::<InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            // A failed report is not asked for again: name it rather than wait out the timeout
            // (Windows CI once timed out here with no word of what the page held).
            if let Some(error) = page.error() {
                panic!(
                    "the report failed after {} requests: {error}",
                    page.requests()
                );
            }
            let total = page.report_total();
            // No games with no account action or sync left and no report on its way: nothing will
            // ask again.
            if page.loaded() && total == Some(0.) && !crate::accounts::handle(cx).read(cx).working()
            {
                panic!(
                    "a report of no games after the sync ended ({} requests)",
                    page.requests()
                );
            }
            // And settled: a report with games can come while the sync still runs, and the sync's
            // end reads it again, replacing the time use shown below (macOS CI, 2026-11-10: timed
            // out waiting for the time use).
            total.is_some_and(|total| total > 0.)
                && page.loaded()
                && !crate::accounts::handle(cx).read(cx).working()
        })
    });
    let shown = |app: &mut Harness| {
        app.with_window(|window, _| {
            window
                .try_find(gpui_kit::ElementId::from("insights-time-use"))
                .is_some()
        })
    };
    assert!(!shown(&mut app), "the showcase games have no clocks");

    let insights = app
        .cx
        .update(|cx| crate::shell::view::<InsightsPage>(cx))
        .expect("the Insights page");
    app.cx.update(|cx| {
        insights.update(cx, |page, cx| {
            page.show_time_use(
                serde_json::from_value(serde_json::json!({
                    "games": 12,
                    "trouble": { "win": 2, "draw": 0, "loss": 3, "total": 5 },
                    "spare": { "win": 5, "draw": 1, "loss": 1, "total": 7 },
                    "phases": [
                        { "phase": "opening", "moves": 120, "seconds": 2.5, "share": 20 },
                        { "phase": "middlegame", "moves": 200, "seconds": 6.1, "share": 80 },
                    ],
                    "clockAt": [{ "move": 20, "games": 10, "player": 41.6, "opponent": 55 }],
                    "blunders": {
                        "games": 6,
                        "short": { "moves": 40, "blunders": 3 },
                        "spare": { "moves": 200, "blunders": 2 },
                    },
                }))
                .expect("a time use"),
                cx,
            )
        })
    });
    app.wait_for("the time use", |window, _| {
        window
            .try_find(gpui_kit::ElementId::from("insights-time-use"))
            .is_some()
    });
}

/// The computer and board games are searched by opponent or opening, as the Lichess games are.
#[gpui_kit::test]
fn board_games_are_searched_by_opponent_or_opening(cx: &mut gpui_kit::TestAppContext) {
    let mut app = mate_in_history(cx);
    // A second game, 1. e4 alone: a King's Pawn Game, but no Wayward Queen Attack.
    app.open("Over the board");
    super::local::wait_resumed(&mut app);
    app.click("local-new");
    app.click("start-local");
    app.wait_for_moves(&[]);
    play_over_the_board(&mut app, &["e4"]);
    app.open("Game history");
    app.find(("history-row", 1usize));

    // Openings are searched even while their names are not shown.
    app.cx
        .update(|cx| crate::settings::change(cx, |s| s.frontend.show_opening_name = false));
    app.click_label("Search by opponent or opening");
    app.type_text("wayward");
    app.wait_for("one game found", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find(("history-row", 1usize)).is_none()
    });
    app.click(("history-row", 0usize));
    app.wait_for_moves(&SCHOLARS_MATE);
    app.click("all-games");

    // Nothing found: Show all games clears the search.
    app.click_label("Search by opponent or opening");
    app.type_text(" gambit");
    app.find("show-all");
    assert!(!app.shows(("history-row", 0usize)));
    app.click("show-all");
    app.find(("history-row", 1usize));
}

/// Home names a variant game's variant, on the last game's card and in its Recent games row.
#[gpui_kit::test]
fn home_names_a_variant_games_variant(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.cx.update(|cx| {
        let played = cx.global::<crate::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            played.save(
                serde_json::from_value(serde_json::json!({
                    "id": "atomic-game",
                    "source": "computer",
                    "setup": {
                        "variant": "atomic",
                        "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    },
                    "moves": ["e2e4", "e7e5"],
                    "white": "You",
                    "black": "Stockfish · Club Player",
                    "result": "1/2-1/2",
                    "reason": "agreement",
                    "finished": true,
                    "timeControl": "300+3",
                    "startedAt": 1_790_000_000_000u64,
                    "updatedAt": 1_790_000_000_000u64,
                }))
                .expect("a played game"),
                cx,
            );
        });
    });
    app.open("Home");
    assert_eq!(app.find("home-opening").label(), Some("Atomic"));
    assert_eq!(
        app.find(("home-game", 0usize)).label(),
        Some("You vs Stockfish · Club Player, Atomic")
    );
}

/// Home's Recent games column holds the longest result, "In progress", inside its badge.
#[gpui_kit::test]
fn home_fits_every_result_badge_in_its_column(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.cx.update(|cx| {
        let played = cx.global::<crate::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            for (index, (result, finished)) in [("*", false), ("1-0", true)].into_iter().enumerate()
            {
                played.save(
                    serde_json::from_value(serde_json::json!({
                        "id": format!("game-{index}"),
                        "source": "computer",
                        "setup": {
                            "variant": "standard",
                            "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                        },
                        "moves": ["e2e4", "e7e5"],
                        "white": "You",
                        "black": "Stockfish",
                        "result": result,
                        "reason": if finished { "resign" } else { "" },
                        "finished": finished,
                        "timeControl": "-",
                        "startedAt": 1_790_000_000_000u64 + index as u64,
                        "updatedAt": 1_790_000_000_000u64 + index as u64,
                    }))
                    .expect("a played game"),
                    cx,
                );
            }
        });
    });
    app.open("Home");
    for index in 0..2usize {
        let column = app.find(("home-game-outcome", index)).bounds();
        assert_eq!(
            column.size.width,
            kchess_ui_board::game_rows::BADGE_WIDTH,
            "the badge outgrew its column"
        );
    }
}
