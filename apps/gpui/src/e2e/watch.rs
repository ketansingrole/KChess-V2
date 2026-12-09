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

