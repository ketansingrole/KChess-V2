//! Chess.com players: added by name in Settings → Accounts, their games listed in History's
//! Online tab and counted in Insights, and removed with their games.

use super::Harness;
use crate::pages::Page;

/// The Online tab's games, once listed: the total and each game's opening.
fn listed(app: &mut Harness, what: &str, ready: impl Fn(usize) -> bool) {
    app.wait_for(what, |_, cx| {
        crate::shell::view::<crate::pages::history::HistoryPage>(cx)
            .and_then(|page| page.read(cx).lichess_listed())
            .is_some_and(|(total, _)| ready(total))
    });
}

#[gpui_kit::test]
fn a_chesscom_player_is_synced_listed_counted_and_removed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open_settings("Accounts");
    assert!(!app.enabled("chesscom-add"), "nothing typed yet");
    app.click_label("Chess.com username");
    app.type_text("e2e_carol");
    app.click("chesscom-add");
    app.find("chesscom-sync-e2e_carol");

    // Both games are in History, under the player's Chess.com account.
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.click(("history-source", 2usize));
    listed(&mut app, "the Chess.com games", |total| total == 2);
    app.click(("lichess-game", 0usize));
    app.find("lichess-all-games");
    app.click("lichess-all-games");

    // Insights count them for that account.
    app.open("Insights");
    app.wait_for("the Chess.com report", |_, cx| {
        crate::shell::view::<crate::pages::insights::InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.loaded()
                && page.query(cx).account == "e2e_carol@chess.com"
                && page.report_total() == Some(2.)
        })
    });

    // Removing the player removes their games.
    app.open_settings("Accounts");
    app.click("chesscom-remove-e2e_carol");
    app.click("ok");
    app.wait_gone("chesscom-sync-e2e_carol");
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.find("history-chesscom");
}

/// Without a Lichess account, Home's activity is the Chess.com player's: ratings from the games
/// synced here, since Chess.com has no profile KChess reads.
#[gpui_kit::test]
fn home_shows_a_chesscom_players_activity(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    app.open_settings("Accounts");
    app.click_label("Chess.com username");
    app.type_text("e2e_dave");
    app.click("chesscom-add");
    app.find("chesscom-sync-e2e_dave");

    app.open("Home");
    app.wait_for("the Rapid card", |window, _| {
        window
            .try_find(gpui_kit::ElementId::from("home-perf-rapid"))
            .and_then(|card| card.label().map(str::to_string))
            .is_some_and(|label| label == "Rapid rating 1500")
    });
    let summary = app.cx.update(|cx| {
        let home = crate::shell::view::<crate::pages::home::HomePage>(cx).expect("Home");
        let card = home.read(cx).activity().expect("the activity card");
        let (heading, handle, games) = card.read(cx).summary();
        (heading, handle, games)
    });
    assert_eq!(summary, ("Chess.com", "@e2e_dave".to_string(), 2.));
    app.find("home-record");
    assert!(
        !app.shows("home-connect"),
        "the player's card stands for the connect line"
    );
    assert!(!app.shows("home-perf-blitz"), "only the speed played");

    // Sync games asks Chess.com for the player's games.
    app.click("home-sync");
    app.wait_for("the sync to finish", |_, cx| {
        !crate::accounts::handle(cx).read(cx).syncing()
    });
    app.find("home-perf-rapid");
}

#[gpui_kit::test]
fn an_unknown_chesscom_player_is_not_added(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open_settings("Accounts");
    app.click_label("Chess.com username");
    app.type_text("nobody_at_all");
    app.click("chesscom-add");
    app.wait_for("the add to finish", |_, cx| {
        !crate::accounts::handle(cx).read(cx).syncing()
    });
    assert!(!app.shows("chesscom-sync-nobody_at_all"));
    assert!(
        app.cx
            .update(|cx| crate::accounts::handle(cx).read(cx).chesscom().is_empty())
    );
}

/// Players looks a Chess.com player up from their public profile and stats: their rating in each
/// speed, and the Record card's rating, best rating and results in the speed chosen.
#[gpui_kit::test]
fn players_looks_up_a_chesscom_player(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    let mut app = Harness::start(cx);
    app.set_online(true);
    app.open("Players");
    app.click(("players-site", 1usize));
    assert!(
        !app.shows("players-board"),
        "Chess.com has no leaderboard here"
    );

    // An unknown player is said so, and nothing is shown.
    app.click_label("Chess.com username");
    app.type_text("nobody_at_all");
    app.press("enter");
    app.wait_for("the unknown player's message", |window, _| {
        window
            .try_find("players-error")
            .and_then(|error| error.label().map(str::to_string))
            == Some("No Chess.com player is called nobody_at_all.".to_string())
    });
    assert!(!app.shows("players-chesscom"));

    app.press("secondary-a");
    app.type_text("e2e_erin");
    app.press("enter");
    app.find("players-chesscom");
    // The speed played most is the one the record opens on.
    let rating = |app: &mut Harness| {
        app.find("players-rating")
            .label()
            .map(str::to_string)
            .unwrap_or_default()
    };
    assert_eq!(rating(&mut app), "1500");
    let shown = app.cx.update(|cx| {
        let page =
            crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("the Players page");
        page.read(cx).chesscom_record()
    });
    assert_eq!(
        shown,
        Some((
            "e2e_erin".to_string(),
            "rapid",
            vec!["rapid", "daily", "blitz"]
        ))
    );

    // Another speed's record.
    // Daily is the second speed offered.
    app.click_label("Rating speed");
    app.press("down");
    app.press("enter");
    app.wait_for("the daily record", |window, _| {
        window
            .try_find("players-rating")
            .and_then(|rating| rating.label().map(str::to_string))
            == Some("1710".to_string())
    });

    // After another player, the first is offered under Recent once the field is emptied (the
    // player open is not), and picking them looks them up again.
    app.click_label("Chess.com username");
    app.press("secondary-a");
    app.type_text("e2e_finn");
    app.press("enter");
    app.wait_for("the second player", |_, cx| {
        crate::player_search::recent(kchess_contracts::types::GameSite::Chesscom, cx)
            == ["e2e_finn", "e2e_erin"]
    });
    app.press("secondary-a");
    app.press("backspace");
    app.click(("players-suggestion", 0usize));
    app.wait_for("the first player again", |_, cx| {
        crate::shell::view::<crate::pages::players::PlayersPage>(cx)
            .and_then(|page| page.read(cx).chesscom_record())
            .is_some_and(|(name, _, _)| name == "e2e_erin")
    });

    // Back on Lichess, the field is Lichess's again.
    app.click(("players-site", 0usize));
    app.with_window(|window, _| {
        assert!(window.try_find_by_label("Lichess username").is_some());
    });
    assert!(!app.shows("players-chesscom"));
}

/// A Chess.com game link opens the synced game from Quick Pick or the import, from the side the
/// player played; before the game is synced, a notice offers to add the player.
#[gpui_kit::test]
fn a_pasted_chesscom_link_opens_the_synced_game(cx: &mut gpui_kit::TestAppContext) {
    use super::palette::{wait_for_first, wait_until_closed};
    let mut app = Harness::start(cx);
    let analysis_orientation = |app: &mut Harness| {
        app.cx.update(|cx| {
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
                .map(|page| page.read(cx).orientation_for_test())
        })
    };

    // Not synced yet, with no Chess.com player: Add player opens where one is added.
    app.press("secondary-k");
    app.type_text("https://www.chess.com/game/live/1002");
    wait_for_first(&mut app, "Open this game on the analysis board");
    app.press("enter");
    wait_until_closed(&mut app);
    app.click("chesscom-link-add");
    app.click_label("Chess.com username");
    app.type_text("e2e_erin");
    app.click("chesscom-add");
    app.find("chesscom-sync-e2e_erin");

    // Synced, it opens from the player's side: Black won this one.
    app.press("secondary-k");
    app.type_text("chess.com/live/game/1002?username=e2e_erin");
    wait_for_first(&mut app, "Open this game on the analysis board");
    app.press("enter");
    wait_until_closed(&mut app);
    app.wait_for_page(Page::Analysis);
    app.find("tree-f2f3 e7e5 g2g4 d8h4");
    assert_eq!(analysis_orientation(&mut app), Some(shakmaty::Color::Black));

    // The import reads it too, and a game that is not synced offers Sync now.
    super::analysis::import(
        &mut app,
        "https://www.chess.com/analysis/game/live/1001?tab=review",
    );
    // The board holds the other game, so it asks first.
    app.click("replace-analysis-discard");
    app.find("tree-e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6");
    assert_eq!(analysis_orientation(&mut app), Some(shakmaty::Color::White));
    super::analysis::import(&mut app, "https://www.chess.com/game/daily/1001");
    app.click("chesscom-link-sync");
    app.wait_for("the sync to finish", |_, cx| {
        !crate::accounts::handle(cx).read(cx).syncing()
    });
}
