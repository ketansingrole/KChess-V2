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

