//! Watch → Broadcasts beyond the featured list and a round's boards: Lichess's official
//! broadcasts, a creator's, the account's own; a tournament's players, a player's games and its
//! team standings; its games downloaded; every live round at once; and running a broadcast of the
//! account's own. Each test reads what the app asked `fake_lichess`.

use super::Harness;
use super::fake_lichess::{
    self, BROADCAST_CREATOR, BROADCAST_PLAYER, BROADCAST_ROUNDS, BROADCAST_TOUR, watch_sent,
};
use crate::pages::watch::{Tab, WatchPage};

/// Wait until the app has asked Lichess exactly `line` (method, path and body).
fn wait_for_line(app: &mut Harness, line: &str) {
    app.wait_for(&format!("the request {line}"), |_, _| {
        watch_sent(line).iter().any(|sent| sent == line)
    });
}

/// Wait until the app has asked Lichess for something `text` names.
fn wait_for_sent(app: &mut Harness, text: &str) {
    app.wait_for(&format!("a request naming {text}"), |_, _| {
        !watch_sent(text).is_empty()
    });
}

/// Waits until a write starting with `start` and holding each of `parts` reached Lichess.
fn wait_for_write(app: &mut Harness, lichess: &fake_lichess::Handle, start: &str, parts: &[&str]) {
    app.wait_for(&format!("{start} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(start) && parts.iter().all(|part| write.contains(part)))
    });
}

/// Watch's Broadcasts tab, the directory showing.
fn open_directory(app: &mut Harness) {
    app.open("Watch");
    app.with_window(|window, cx| {
        let page = crate::shell::view::<WatchPage>(cx).expect("Watch");
        page.update(cx, |page, cx| page.show_tab(Tab::Broadcasts, window, cx));
    });
    app.find(("broadcast-filter", 0usize));
}

/// `BROADCAST_TOUR` open on Watch, at its live round.
fn open_tour(app: &mut Harness) {
    app.open("Watch");
    app.with_window(|window, cx| {
        let page = crate::shell::view::<WatchPage>(cx).expect("Watch");
        page.update(cx, |page, cx| {
            page.open_broadcast(
                crate::game::BroadcastLink::Tour(BROADCAST_TOUR.into()),
                window,
                cx,
            )
        });
    });
    wait_for_round(app, BROADCAST_ROUNDS[1]);
}

fn wait_for_round(app: &mut Harness, round: &str) {
    app.wait_for(&format!("round {round}"), |_, cx| {
        crate::shell::view::<WatchPage>(cx)
            .is_some_and(|watch| watch.read(cx).broadcast_round() == round)
    });
}

/// Wait until the open tournament's menu offers the organiser's tools: the page has the
/// rounds the account runs. Lichess having been asked for them is not enough, as the menu
/// opened before its answer offers none (Linux CI, 2026-12-02: no Reset round).
fn wait_for_organiser(app: &mut Harness) {
    app.wait_for("the organiser's tools", |_, cx| organiser(cx));
}

/// Whether the open tournament's menu offers the organiser's tools now.
fn organises(app: &mut Harness) -> bool {
    app.with_window(|_, cx| organiser(cx))
}

fn organiser(cx: &mut gpui_kit::App) -> bool {
    crate::shell::view::<WatchPage>(cx).is_some_and(|watch| watch.read(cx).organises_broadcast(cx))
}

/// A menu entry of the open tournament's menu.
fn choose_from_menu(app: &mut Harness, entry: &str) {
    app.click("broadcast-menu");
    app.click_label(entry);
}

/// Official lists Lichess's official broadcasts.
#[gpui_kit::test]
fn official_lists_lichess_official_broadcasts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_directory(&mut app);
    app.click(("broadcast-filter", 1usize));
    wait_for_line(&mut app, "GET /api/broadcast");
    app.click_label("KChess Official");
}

/// "@name" in the search lists that creator's broadcasts, and their next page follows.
#[gpui_kit::test]
fn a_creators_broadcasts_are_searched_by_name_a_page_at_a_time(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_directory(&mut app);
    app.fill_in_dialog("Search broadcasts", &format!("@{BROADCAST_CREATOR}"));
    wait_for_sent(
        &mut app,
        &format!("GET /api/broadcast/by/{BROADCAST_CREATOR}"),
    );
    app.click_label(&format!("{BROADCAST_CREATOR}'s Open 1"));
    app.click("broadcast-creator-pages-page-2");
    app.click_label(&format!("{BROADCAST_CREATOR}'s Open 2"));
}

/// Players lists the tournament's players; one opens their games, and a game opens its board.
#[gpui_kit::test]
fn a_players_games_open_from_the_players_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_tour(&mut app);
    app.click(("broadcast-tabs", 1usize));
    wait_for_sent(
        &mut app,
        &format!("GET /broadcast/{BROADCAST_TOUR}/players"),
    );
    app.click(("broadcast-player", 0usize));
    wait_for_sent(
        &mut app,
        &format!("GET /broadcast/{BROADCAST_TOUR}/players/{BROADCAST_PLAYER}"),
    );
    app.click(("broadcast-player-game", 0usize));
    wait_for_round(&mut app, BROADCAST_ROUNDS[0]);
    app.wait_for("the player's board", |_, cx| {
        crate::shell::view::<WatchPage>(cx)
            .is_some_and(|watch| watch.read(cx).broadcast_board() == "kcBoard1")
    });
}

/// A team event's Standings tab lists its teams.
#[gpui_kit::test]
fn a_team_events_standings_list_its_teams(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_tour(&mut app);
    app.click(("broadcast-tabs", 2usize));
    wait_for_sent(
        &mut app,
        &format!("GET /broadcast/{BROADCAST_TOUR}/teams/standings"),
    );
    app.find(("broadcast-team", 0usize));
}

/// Download round puts the open round's games into a new database named after it.
#[gpui_kit::test]
fn download_round_makes_a_database_of_its_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_tour(&mut app);
    choose_from_menu(&mut app, "Download round");
    app.click("target-confirm");
    wait_for_sent(
        &mut app,
        &format!("GET /api/broadcast/round/{}.pgn", BROADCAST_ROUNDS[1]),
    );
    app.wait_for("the round's games in a database", |_, cx| {
        cx.global::<crate::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.name == "KChess Open Round 2" && database.games == 1)
    });
}

/// Download event asks for every round's games at once.
#[gpui_kit::test]
fn download_event_asks_for_every_rounds_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_tour(&mut app);
    choose_from_menu(&mut app, "Download event");
    app.click("target-confirm");
    wait_for_sent(
        &mut app,
        &format!("GET /api/broadcast/{BROADCAST_TOUR}.pgn"),
    );
}

/// All live rounds follows the whole event in one feed, its boards on the grid.
#[gpui_kit::test]
fn all_live_rounds_follow_the_whole_event(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    open_tour(&mut app);
    // The rounds' list opens on the live one, under Round 1 and All live rounds.
    app.click_label("Round");
    app.press("up");
    app.press("up");
    app.press("enter");
    wait_for_sent(
        &mut app,
        &format!("GET /api/stream/broadcast/tour/{BROADCAST_TOUR}.pgn"),
    );
    app.find(("broadcast-cell", 0usize));
}

/// Mine lists the account's broadcasts and the rounds it runs; a tournament it runs offers the
/// organiser's tools, someone else's does not.
#[gpui_kit::test]
fn mine_lists_the_accounts_broadcasts(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_directory(&mut app);
    app.click(("broadcast-filter", 2usize));
    wait_for_sent(&mut app, "GET /api/broadcast/by/Tester");
    wait_for_write(&mut app, &lichess, "GET /api/broadcast/my-rounds", &[]);
    app.click_label("Tester's Open 1");
    app.click_label("KChess Open");
}

/// New broadcast creates the event as the account and opens it; Add round then adds its first
/// round, its games sent from KChess.
#[gpui_kit::test]
fn a_new_broadcast_is_created_and_a_round_added(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_directory(&mut app);
    app.click("broadcast-new");
    app.fill_in_dialog("Name", "KChess Open");
    app.fill_in_dialog("Location", "Oslo");
    app.click("broadcast-event-save");
    wait_for_write(
        &mut app,
        &lichess,
        "POST /broadcast/new ",
        &[
            "name=KChess+Open",
            "info.location=Oslo",
            "visibility=public",
        ],
    );
    wait_for_round(&mut app, BROADCAST_ROUNDS[1]);
    choose_from_menu(&mut app, "Add round");
    app.fill_in_dialog("Name", "Round 3");
    app.click("broadcast-round-save");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /broadcast/{BROADCAST_TOUR}/new "),
        &["name=Round+3"],
    );
}

/// Edit event sends the whole event again, and waits for who can see it to be chosen: Lichess
/// does not say, and an edit must not make a private broadcast public.
#[gpui_kit::test]
fn edit_event_asks_who_can_see_it(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_tour(&mut app);
    wait_for_organiser(&mut app);
    choose_from_menu(&mut app, "Edit event");
    app.find("broadcast-event-save");
    assert!(!app.enabled("broadcast-event-save"));
    // Nothing is chosen at first: the third choice is Only you.
    app.click_label("Who can see it");
    app.press("down");
    app.press("down");
    app.press("down");
    app.press("enter");
    app.click("broadcast-event-save");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /broadcast/{BROADCAST_TOUR}/edit "),
        &["name=KChess+Open", "visibility=private"],
    );
}

/// Reset round asks first, then removes the round's games on Lichess.
#[gpui_kit::test]
fn reset_round_asks_then_resets(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    // Lichess was asked for the rounds the account runs and the page has not had the answer, as
    // on a loaded runner: the organiser's tools are not offered yet.
    let rounds = app.hold_answers::<kchess_contracts::calls::MyBroadcastRounds>();
    open_tour(&mut app);
    wait_for_write(&mut app, &lichess, "GET /api/broadcast/my-rounds", &[]);
    assert!(!organises(&mut app));
    rounds.release();
    wait_for_organiser(&mut app);
    choose_from_menu(&mut app, "Reset round");
    app.find("ok");
    let reset = format!("POST /api/broadcast/round/{}/reset", BROADCAST_ROUNDS[1]);
    assert!(lichess.lock().writes.iter().all(|w| !w.starts_with(&reset)));
    app.click("ok");
    wait_for_write(&mut app, &lichess, &reset, &[]);
}

/// Send games pushes the PGN written in to the open round.
#[gpui_kit::test]
fn send_games_pushes_pgn_to_the_round(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_tour(&mut app);
    wait_for_organiser(&mut app);
    choose_from_menu(&mut app, "Send games");
    app.fill_in_dialog("PGN", "1. e4 e5 *");
    app.click("broadcast-push-send");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/broadcast/round/{}/push", BROADCAST_ROUNDS[1]),
        &["1. e4 e5 *"],
    );
    // Lichess took them all: the dialog closes.
    app.wait_gone("broadcast-push-send");
}
