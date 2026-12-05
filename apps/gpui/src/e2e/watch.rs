//! Watch: a player's game found from their name, its spectators' chat, the followed players'
//! games, boards side by side, a channel's other games, Lichess's featured game and the
//! streamers and simuls. Each test reads what the app asked `fake_lichess` (`watch_sent`), by ids no other
//! test uses.

use super::Harness;
use super::fake_lichess::{
    FOLLOWED_GAME, FOLLOWED_PAIR, IDLE_PLAYER, MORE_GAMES, SIMUL_GAME, STREAMED_GAME, STREAMER,
    THINKING_GAME, TV_FEATURED, WATCHED_GAME, WATCHED_PLAYER, watch_sent,
};
use crate::pages::watch::Tab;

/// Wait until the app has asked Lichess for something `text` names.
fn wait_for_sent(app: &mut Harness, text: &str) -> Vec<String> {
    app.wait_for(&format!("a request naming {text}"), |_, _| {
        !watch_sent(text).is_empty()
    });
    watch_sent(text)
}

/// A point over Watch beside its tabs, rather than over a list that scrolls on its own.
fn over_page() -> gpui_kit::Point<gpui_kit::Pixels> {
    gpui_kit::point(gpui_kit::px(600.), gpui_kit::px(100.))
}

/// Show one of Watch's tabs, as its pill does (the pills may have scrolled out of reach).
fn choose_tab(app: &mut Harness, tab: Tab) {
    app.with_window(|window, cx| {
        let page = crate::shell::view::<crate::pages::watch::WatchPage>(cx).expect("Watch");
        page.update(cx, |page, cx| page.show_tab(tab, window, cx));
    });
    app.find(super::tab("watch-tabs", tab));
}

/// Scroll Watch until `id` shows: the strips and boards sit below the board, past the window's
/// height.
fn reveal(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::test::TestWindowExt as _;
    let id = id.into();
    let over_page = over_page();
    // An element below the window is not drawn: scroll until it is, for as long as `find` waits.
    // A count of scrolls ran out on a slow Windows runner before Rapid's other games loaded, so
    // their buttons came below the window and stayed there (2026-12-02).
    let started = std::time::Instant::now();
    while started.elapsed() < super::TIMEOUT {
        let shown = app.with_window(|window, _| {
            window
                .try_find(id.clone())
                .is_some_and(|element| element.visible())
        });
        if shown {
            return;
        }
        app.scroll_point(over_page, gpui_kit::px(-200.));
    }
    app.find(id);
}

/// The spectator stream of `game` opened, and this app's Watch shows it (other tests watch the
/// same games).
fn watching(app: &mut Harness, game: &str) {
    let opened = wait_for_sent(app, &format!("/api/stream/game/{game}"));
    assert_eq!(opened[0], format!("GET /api/stream/game/{game}"));
    app.find("watch-stop");
    app.wait_for(&format!("{game} on the board"), |_, cx| {
        crate::shell::view::<crate::pages::watch::WatchPage>(cx)
            .is_some_and(|page| page.read(cx).board_game().as_deref() == Some(game))
    });
}

/// Players' Watch button asks Lichess for the game the player is playing and watches it: before,
/// it showed only when the status read had the game's id, which Lichess often leaves out.
#[gpui_kit::test]
fn players_watch_finds_the_game_the_player_is_playing(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::players::open_player(WATCHED_PLAYER, window, cx));
    app.click("players-watch");
    let asked = wait_for_sent(
        &mut app,
        &format!("/api/user/{WATCHED_PLAYER}/current-game"),
    );
    // Following's test asks for the same player: every line is this same ask.
    assert_eq!(
        asked[0],
        format!("GET /api/user/{WATCHED_PLAYER}/current-game")
    );
    watching(&mut app, WATCHED_GAME);
}

/// Following's Watch button finds the followed player's game the same way.
#[gpui_kit::test]
fn following_watch_finds_the_game_the_player_is_playing(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open("Following");
    super::online::follow(&mut app, WATCHED_PLAYER);
    app.click(("friend-watch", 0usize));
    wait_for_sent(
        &mut app,
        &format!("/api/user/{WATCHED_PLAYER}/current-game"),
    );
    watching(&mut app, WATCHED_GAME);
}

/// A player whose last game is over is not watched: Watch says they are not playing, and no
/// finished game is opened as if it were live.
#[gpui_kit::test]
fn a_player_who_is_not_playing_is_not_watched(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| {
        kchess_ui_nav::link::follow(
            kchess_ui_nav::link::Link::WatchPlayer(IDLE_PLAYER.into()),
            window,
            cx,
        )
    });
    wait_for_sent(&mut app, &format!("/api/user/{IDLE_PLAYER}/current-game"));
    app.find("watch-error");
    assert!(watch_sent("/api/stream/game/kcIvoOld").is_empty());
    assert!(!app.shows("watch-stop"));
}

/// The watched game's spectators' chat shows beside it.
#[gpui_kit::test]
fn a_watched_games_chat_shows_beside_it(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::watch::watch_game(WATCHED_GAME, window, cx));
    let read = wait_for_sent(&mut app, &format!("/api/game/{WATCHED_GAME}/chat"));
    assert_eq!(read[0], format!("GET /api/game/{WATCHED_GAME}/chat"));
    reveal(&mut app, "watch-chat");
}

/// 2026-12-03: the chat was read only as moves came, so while the players thought, a minute
/// or more, it showed nothing new. It is read again every 15 seconds, moves or none.
#[gpui_kit::test]
fn a_watched_games_chat_is_read_again_while_its_players_think(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::watch::watch_game(THINKING_GAME, window, cx));
    let chat = format!("/api/game/{THINKING_GAME}/chat");
    wait_for_sent(&mut app, &chat);
    reveal(&mut app, "watch-chat");
    assert_eq!(watch_sent(&chat).len(), 1);
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(16));
    app.wait_for("the chat read again", |_, _| watch_sent(&chat).len() == 2);
}

/// Watch's Following tab lists the games the followed players play against each other from
/// Lichess's games stream, and one of them goes on the boards side by side from there.
#[gpui_kit::test]
fn following_lists_the_followed_players_games_and_adds_one_to_the_boards(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open("Following");
    for (index, name) in FOLLOWED_PAIR.iter().enumerate() {
        super::online::follow(&mut app, name);
        app.find(("friend-name", index));
    }
    app.open("Watch");
    choose_tab(&mut app, Tab::Friends);
    reveal(&mut app, ("watch-following-game", 0usize));
    let asked = wait_for_sent(&mut app, "/api/stream/games-by-users");
    let names: Vec<String> = asked
        .iter()
        .filter_map(|line| line.strip_prefix("POST /api/stream/games-by-users "))
        .flat_map(|body| body.split(','))
        .map(str::to_lowercase)
        .collect();
    for name in FOLLOWED_PAIR {
        assert!(names.contains(&name.to_lowercase()), "{name} in {asked:?}");
    }

    reveal(&mut app, ("watch-following-board", 0usize));
    app.click(("watch-following-board", 0usize));
    // Another test opens boards too: only a stream with this game is this one's.
    let opened = wait_for_sent(&mut app, &format!(" {FOLLOWED_GAME}"));
    assert!(
        opened[0].starts_with("POST /api/stream/games/kchess-"),
        "{opened:?}"
    );
    choose_tab(&mut app, Tab::Boards);
    reveal(&mut app, ("watch-board", 0usize));
}

/// A game added while the boards are open joins their stream through `/add`, not a new stream;
/// removing every board closes it.
#[gpui_kit::test]
fn tv_games_are_added_to_the_open_boards_and_removed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::watch::open_channel("rapid".into(), window, cx));
    reveal(&mut app, ("watch-more-add", 0usize));
    app.click(("watch-more-add", 0usize));
    let opened = wait_for_sent(&mut app, &format!(" {}", MORE_GAMES[0]));
    let stream = opened
        .iter()
        .find_map(|line| {
            line.strip_prefix("POST ")
                .and_then(|line| line.strip_suffix(&format!(" {}", MORE_GAMES[0])))
                .filter(|path| path.starts_with("/api/stream/games/kchess-"))
        })
        .unwrap_or_else(|| panic!("the boards' stream in {opened:?}"))
        .to_string();
    app.wait_for("the first board on", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find(("watch-more-add", 0usize))
            .is_some_and(|button| button.disabled() == Some(true))
    });
    reveal(&mut app, ("watch-more-add", 1usize));
    app.click(("watch-more-add", 1usize));
    let added = wait_for_sent(&mut app, &format!("{stream}/add"));
    assert_eq!(added, [format!("POST {stream}/add {}", MORE_GAMES[1])]);
    assert_eq!(
        watch_sent("POST /api/stream/games/kchess-")
            .iter()
            .filter(|line| !line.contains("/add") && line.contains("kcMore"))
            .count(),
        1,
        "one stream for both boards"
    );

    // The board left goes on in a stream of its own: the removed game, once kept in the old
    // one, counted against its limit.
    let alone = format!(" {}", MORE_GAMES[0]);
    let reopened = move || {
        watch_sent("POST /api/stream/games/kchess-")
            .into_iter()
            .filter(|line| !line.contains("/add") && line.ends_with(&alone))
            .count()
    };
    let before = reopened();
    choose_tab(&mut app, Tab::Boards);
    reveal(&mut app, ("watch-board-remove", 1usize));
    app.click(("watch-board-remove", 1usize));
    app.wait_gone(("watch-board", 1usize));
    reveal(&mut app, ("watch-board", 0usize));
    app.wait_for("the boards' stream reopened", |_, _| reopened() > before);
}

/// Rapid's other games show under its featured one, and one opens from there.
#[gpui_kit::test]
fn a_channels_other_games_are_watched_from_its_strip(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::watch::open_channel("rapid".into(), window, cx));
    // Another test opens Rapid too: every line is this one's ask.
    let asked = wait_for_sent(&mut app, "GET /api/tv/rapid");
    assert_eq!(asked[0], "GET /api/tv/rapid");
    reveal(&mut app, ("watch-more-board", 1usize));
    app.click(("watch-more-board", 1usize));
    watching(&mut app, MORE_GAMES[1]);
}

/// Featured heads TV's channels and watches Lichess's own featured game.
#[gpui_kit::test]
fn featured_watches_lichess_tvs_own_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Watch");
    // Lichess is out of reach for TV's channel list here (`fake_lichess`): the list as it would
    // answer, so TV is not shown as unreachable.
    app.with_window(|_, cx| {
        let page = crate::shell::view::<crate::pages::watch::WatchPage>(cx).expect("Watch");
        page.update(cx, |page, cx| {
            page.show_channels(
                vec![kchess_contracts::types::TvChannel {
                    key: "blitz".into(),
                    label: "Blitz".into(),
                    game_id: None,
                    player: None,
                }],
                cx,
            )
        });
    });
    reveal(&mut app, ("watch-channel", 0usize));
    assert_eq!(
        app.find(("watch-channel", 0usize)).label(),
        Some("Featured")
    );
    app.click(("watch-channel", 0usize));
    wait_for_sent(&mut app, "GET /api/tv/feed");
    app.find("watch-stop");
    app.wait_for("the featured game", |_, cx| {
        crate::shell::view::<crate::pages::watch::WatchPage>(cx)
            .is_some_and(|page| page.read(cx).board_game().as_deref() == Some(TV_FEATURED))
    });
}

/// Streamers lists who streams now; opening one watches their Lichess game.
#[gpui_kit::test]
fn a_streamer_opens_their_lichess_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Watch");
    choose_tab(&mut app, Tab::Streamers);
    wait_for_sent(&mut app, "GET /api/streamer/live");
    reveal(&mut app, ("watch-streamer", 0usize));
    app.click(("watch-streamer", 0usize));
    wait_for_sent(&mut app, &format!("/api/user/{STREAMER}/current-game"));
    watching(&mut app, STREAMED_GAME);
}

/// Simuls lists the simul running before the one still taking players; the running one opens
/// its host's game, and the other only says who waits.
#[gpui_kit::test]
fn a_running_simul_opens_its_hosts_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Watch");
    choose_tab(&mut app, Tab::Simuls);
    wait_for_sent(&mut app, "GET /api/simul");
    reveal(&mut app, ("watch-simul", 1usize));
    let waiting = app.find(("watch-simul", 1usize));
    assert_eq!(
        waiting.label(),
        Some("Walter simul, 2210 · Standard · 4 waiting")
    );
    reveal(&mut app, ("watch-simul", 0usize));
    assert_eq!(
        app.find(("watch-simul", 0usize)).label(),
        Some("Watch Simone simul")
    );
    app.click(("watch-simul", 0usize));
    watching(&mut app, SIMUL_GAME);
}
