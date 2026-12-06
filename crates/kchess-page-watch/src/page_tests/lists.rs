//! Following, Streamers, Simuls, TV's other games and the boards side by side.

use kchess_ui_nav::page::PageView;

use super::*;
use crate::Tab;

/// The followed players' games stream's session, as the core answers it.
const FOLLOWING: u64 = 40;
/// The boards' stream's session.
const BOARDS: u64 = 50;

/// A games stream's update: `games` now, and whether it ended (with `error`, unless empty).
fn games_update(session: u64, games: Vec<Value>, ended: Option<&str>) -> CoreEvent {
    let mut update = json!({ "session": session, "games": games });
    if let Some(error) = ended {
        update["ended"] = json!(true);
        if !error.is_empty() {
            update["error"] = json!(error);
        }
    }
    CoreEvent::WatchGames(from(update))
}

/// Presence: carol plays a game of her own, dave is online and idle, erin is offline.
fn presence() -> Value {
    json!({ "users": {
        "carol": { "online": true, "playing": true, "playingId": "carolgame" },
        "dave": { "online": true, "playing": false },
        "erin": { "online": false, "playing": false },
    }, "latencyMs": 10 })
}

/// A player's current game, found by their name.
fn current_game(
    call: calls::CurrentGame,
) -> Result<kchess_contracts::types::PlayerGame, kchess_contracts::CoreError> {
    Ok(from(json!({
        "gameId": format!("{}-now", call.username.0),
        "ongoing": true,
    })))
}

/// The page on Following, with carol, dave and erin followed.
fn following(cx: &mut gpui_kit::TestAppContext) -> Watch {
    let mut page = open_with(cx, &["carol", "dave", "erin"], |script| {
        script
            .answer::<calls::Presence>(from(presence()))
            .answer::<calls::WatchPlayersGames>(FOLLOWING)
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(())
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Friends);
    page
}

/// Following streams the games the followed players play each other, lists each one playing
/// someone else, and watches either.
#[gpui_kit::test]
fn following_lists_the_followed_players_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = following(cx);
    assert_eq!(
        page.script.count::<calls::Presence>(),
        1,
        "once, as the page shows"
    );
    let streamed = page.script.calls::<calls::WatchPlayersGames>();
    assert_eq!(
        streamed.last(),
        Some(&vec![json!(["carol", "dave", "erin"])])
    );
    assert!(page.read(|page| page.online("Dave")));
    assert!(!page.read(|page| page.online("erin")));

    // carol plays someone else: her row finds her game.
    page.click(("watch-friend-game", 0usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "carol-now" }));

    // dave and erin play each other: listed once, as a game.
    page.emit(games_update(
        FOLLOWING,
        vec![live_game("de", "dave", "erin")],
        None,
    ));
    assert!(page.shows(("watch-following-game", 0usize)));
    page.click(("watch-following-watch", 0usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "de" }));

    // Add to boards from the list.
    page.click(("watch-following-board", 0usize));
    assert_eq!(
        page.script.calls::<calls::WatchGames>().last(),
        Some(&vec![json!(["de"])])
    );
    assert_eq!(
        page.label(("watch-following-board", 0usize)).as_deref(),
        Some("On the boards")
    );

    // Refresh reads presence and the games again.
    let reads = page.script.count::<calls::Presence>();
    page.click("watch-friends-refresh");
    assert_eq!(page.script.count::<calls::Presence>(), reads + 1);

    // The stream ending says so; leaving Following stops it.
    page.emit(games_update(FOLLOWING, Vec::new(), Some("")));
    assert!(page.shows("watch-following-error"));
    page.click("watch-friends-refresh");
    let stopped = page.script.count::<calls::StopGames>();
    page.tab(Tab::Tv);
    assert_eq!(page.script.count::<calls::StopGames>(), stopped + 1);
}

/// Following says when no followed player is playing, and lists nothing with none followed.
#[gpui_kit::test]
fn following_says_when_nobody_plays(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave"], |script| {
        script
            .answer::<calls::Presence>(from(json!({ "users": {
                "dave": { "online": false, "playing": false },
            }, "latencyMs": 1 })))
            .answer::<calls::WatchPlayersGames>(FOLLOWING);
    });
    page.show();
    page.tab(Tab::Friends);
    assert!(page.shows("watch-friends-none"));
}

/// With nobody followed, Following streams nothing and says nobody plays only of players
/// followed.
#[gpui_kit::test]
fn following_with_nobody_followed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |_| {});
    page.show();
    page.tab(Tab::Friends);
    assert!(!page.shows("watch-friends-none"));
    assert_eq!(page.script.count::<calls::WatchPlayersGames>(), 0);
    assert_eq!(page.script.count::<calls::Presence>(), 0);
}

/// Presence that cannot be read, and a games stream that fails to start, say why.
#[gpui_kit::test]
fn following_failures_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave"], |script| {
        script
            .fail::<calls::Presence>("Lichess is not answering")
            .fail::<calls::WatchPlayersGames>("The stream failed");
    });
    page.show();
    page.tab(Tab::Friends);
    assert!(page.read(|page| page.presence_error.is_some()));
    assert!(page.shows("watch-following-error"));
    assert!(!page.shows("watch-friends-none"), "unknown, not none");
}

/// Games updates of a stream not yet answered are kept and shown once it is; another stream's
/// are not.
#[gpui_kit::test]
fn a_streams_early_update_is_shown_once_it_starts(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave", "erin"], |script| {
        script
            .answer::<calls::Presence>(from(presence()))
            .answer::<calls::WatchPlayersGames>(FOLLOWING);
    });
    page.show();
    let held = page.script.hold::<calls::WatchPlayersGames>();
    page.tab(Tab::Friends);
    page.emit(games_update(
        FOLLOWING,
        vec![live_game("de", "dave", "erin")],
        None,
    ));
    page.emit(games_update(99, Vec::new(), None));
    assert!(!page.shows(("watch-following-game", 0usize)));
    drop(held);
    page.settle();
    assert!(page.shows(("watch-following-game", 0usize)));
}

/// TV's other games show under the game; one is watched, others added to the boards.
#[gpui_kit::test]
fn tvs_other_games_are_watched_and_added_to_the_boards(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::TvChannelGames>(from(json!([
                live_game("m1", "Fast", "Faster"),
                live_game("m2", "Slow", "Slower"),
            ])))
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(());
    });
    page.show();
    assert!(
        !page.shows(("watch-more-board", 0usize)),
        "not before a game is on"
    );
    page.emit(frame(1, "g1", json!({})));
    page.reveal(("watch-more-board", 1usize));
    page.click(("watch-more-board", 1usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "m2" }));

    page.emit(frame(1, "m2", json!({})));
    page.reveal(("watch-more-add", 1usize));
    page.click(("watch-more-add", 0usize));
    assert_eq!(page.script.calls::<calls::WatchGames>(), [[json!(["m1"])]]);
    page.click(("watch-more-add", 1usize));
    assert_eq!(
        page.script.calls::<calls::AddWatchedGames>(),
        [[json!(BOARDS), json!(["m2"])]]
    );

    // The same channel shown again does not ask twice.
    let asked = page.script.count::<calls::TvChannelGames>();
    page.on_page(|page, _, cx| page.load_more_games("best", cx));
    assert_eq!(page.script.count::<calls::TvChannelGames>(), asked);
}

/// TV's other games that fail to load say why, and Try again asks again.
#[gpui_kit::test]
fn tvs_other_games_that_fail_are_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail::<calls::TvChannelGames>("Lichess is not answering");
    });
    page.show();
    page.emit(frame(1, "g1", json!({})));
    assert!(page.shows("watch-more-error"));
    page.script
        .answer::<calls::TvChannelGames>(from(json!([live_game("m1", "A", "B")])));
    page.click("watch-more-retry");
    assert!(!page.shows("watch-more-error"));
    assert!(page.shows(("watch-more-board", 0usize)));
}

/// The boards side by side: each picked game's board and status; a board opens its game, its
/// Remove reopens the stream without it, and the last one closes it.
#[gpui_kit::test]
fn the_boards_side_by_side(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(());
    });
    page.show();
    page.tab(Tab::Boards);
    assert!(!page.shows(("watch-board", 0usize)), "nothing picked");

    page.on_page(|page, _, cx| {
        page.add_board("b1".into(), cx);
        page.add_board("b2".into(), cx);
        page.add_board("b1".into(), cx);
    });
    // A game picked while the stream starts joins it once it has.
    assert_eq!(page.script.calls::<calls::WatchGames>(), [[json!(["b1"])]]);
    assert_eq!(
        page.script.calls::<calls::AddWatchedGames>(),
        [[json!(BOARDS), json!(["b2"])]]
    );
    assert!(page.shows(("watch-board-status", 0usize)));
    page.on_page(|page, _, cx| page.add_board("b3".into(), cx));
    assert_eq!(page.script.count::<calls::AddWatchedGames>(), 2);
    let mut over = live_game("b2", "Gina", "Hal");
    over["finished"] = json!(true);
    over["winner"] = json!("black");
    over["status"] = json!("resign");
    page.emit(games_update(
        BOARDS,
        vec![
            live_game("b1", "Eve", "Finn"),
            over,
            live_game("x", "Not", "Picked"),
        ],
        None,
    ));
    assert_eq!(
        page.read(|page| page.games.boards.len()),
        2,
        "only the games picked"
    );
    assert!(page.shows(("watch-board", 2usize)));

    page.reveal(("watch-board-remove", 0usize));
    page.click(("watch-board-remove", 0usize));
    assert_eq!(
        page.script.calls::<calls::WatchGames>().last(),
        Some(&vec![json!(["b2", "b3"])])
    );
    assert_eq!(page.script.calls::<calls::StopGames>(), [[json!(BOARDS)]]);

    page.reveal(("watch-board", 0usize));
    page.click(("watch-board", 0usize));
    assert_eq!(page.read(|page| page.tab), Tab::Friends);
    assert_eq!(page.last_watched(), json!({ "gameId": "b2" }));

    page.tab(Tab::Boards);
    page.on_page(|page, _, cx| {
        page.remove_board("b2", cx);
        page.remove_board("b3", cx);
        page.remove_board("b3", cx);
    });
    assert!(page.read(|page| page.games.picked.is_empty()));
    assert!(!page.shows(("watch-board", 0usize)));
}

/// Boards whose stream ends say why, and Try again opens it again; at most twelve are watched.
#[gpui_kit::test]
fn the_boards_stream_ending_is_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(());
    });
    page.show();
    page.tab(Tab::Boards);
    page.on_page(|page, _, cx| {
        for index in 0..14 {
            page.add_board(format!("b{index}"), cx);
        }
    });
    assert_eq!(page.read(|page| page.games.picked.len()), 12);
    assert!(page.read(|page| page.boards_full()));
    page.emit(games_update(BOARDS, Vec::new(), Some("Lichess closed it")));
    assert!(page.shows("watch-boards-error"));
    let opened = page.script.count::<calls::WatchGames>();
    page.click("watch-boards-retry");
    assert_eq!(page.script.count::<calls::WatchGames>(), opened + 1);
    assert!(!page.shows("watch-boards-error"));

    // A boards stream that fails to start says why; a reconnection opens it again.
    page.script.fail::<calls::WatchGames>("No stream");
    page.on_page(|page, _, cx| page.start_boards(cx));
    assert!(page.shows("watch-boards-error"));
    page.script.answer::<calls::WatchGames>(BOARDS + 1);
    page.reconnect();
    assert!(!page.shows("watch-boards-error"));

    // A game the stream does not take says why.
    page.on_page(|page, _, cx| page.remove_board("b0", cx));
    page.script.fail::<calls::AddWatchedGames>("Full");
    page.on_page(|page, _, cx| page.add_board("late".into(), cx));
    assert!(page.shows("watch-boards-error"));
}

/// Streamers lists who is streaming; a row watches their game; an empty list says so, and one
/// that fails says why.
#[gpui_kit::test]
fn streamers_are_listed_and_watched(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::LiveStreamers>(from(json!([
                { "name": "streamy", "title": "IM", "status": "Speedruns!" },
                { "name": "quiet", "headline": "Chess talk" },
            ])))
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Streamers);
    assert_eq!(page.script.count::<calls::LiveStreamers>(), 1);
    assert!(page.shows_label("Watch IM streamy"));
    page.click(("watch-streamer", 1usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "quiet-now" }));
    assert_eq!(
        page.read(|page| page.tab),
        Tab::Streamers,
        "stays on the tab"
    );

    page.script.answer::<calls::LiveStreamers>(Vec::new());
    page.click("watch-streamers-refresh");
    assert!(page.shows("watch-streamers-none"));

    page.script
        .fail::<calls::LiveStreamers>("Lichess is not answering");
    page.click("watch-streamers-refresh");
    assert!(!page.shows("watch-streamers-none"));
    assert!(page.read(|page| page.games.streamers_load.error().is_some()));
}

/// Simuls lists those running, whose host's game a row watches, then those taking players.
#[gpui_kit::test]
fn simuls_are_listed_and_watched(cx: &mut gpui_kit::TestAppContext) {
    let simul = |id: &str, running: bool, game: Option<&str>| {
        let mut simul = json!({
            "id": id, "name": format!("{id} simul"), "host": format!("{id}host"),
            "hostTitle": "GM", "hostRating": 2600, "variants": ["Standard"],
            "running": running, "applicants": 1, "pairings": 20,
            "startsAt": 1_900_000_000_000_i64,
        });
        if let Some(game) = game {
            simul["hostGame"] = json!(game);
        }
        simul
    };
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::CurrentSimuls>(from(json!([
                simul("on", true, Some("hostgame")),
                simul("nogame", true, None),
                simul("later", false, None),
            ])))
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Simuls);
    assert!(page.shows_label("Watch on simul"));
    page.click(("watch-simul", 0usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "hostgame" }));
    page.click(("watch-simul", 1usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "nogamehost-now" }));
    let watches = page.watched().len();
    page.click(("watch-simul", 2usize));
    assert_eq!(
        page.watched().len(),
        watches,
        "not running: nothing to watch"
    );

    page.script.answer::<calls::CurrentSimuls>(Vec::new());
    page.click("watch-simuls-refresh");
    assert!(page.shows("watch-simuls-none"));
}

/// The tab chosen by its pill is kept, so the page opens on it next time; the command palette
/// offers each tab.
#[gpui_kit::test]
fn the_tab_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click_label("Streamers");
    assert_eq!(page.read(|page| page.tab), Tab::Streamers);
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).watch_tab.clone());
    assert_eq!(kept.as_deref(), Some("streamers"));
    let places = page.read_with(|_, cx| WatchPage::places(cx).len());
    assert_eq!(places, 6);
}
