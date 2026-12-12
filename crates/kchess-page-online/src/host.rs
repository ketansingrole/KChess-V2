use gpui_kit::{App, Global};
use kchess_contracts::types::{NotificationKind, OngoingGame};

#[derive(Clone, Copy)]
pub struct Alerts {
    pub desktop: fn(kind: NotificationKind, title: &str, body: &str, cx: &mut App),
    pub your_move: fn(game: &OngoingGame, cx: &mut App),
    pub challenge: fn(id: &str, title: &str, body: &str, cx: &mut App),
}

impl Global for Alerts {}

fn alerts(cx: &App) -> Option<Alerts> {
    cx.try_global::<Alerts>().copied()
}

pub(crate) fn desktop(kind: NotificationKind, title: &str, body: &str, cx: &mut App) {
    if let Some(alerts) = alerts(cx) {
        (alerts.desktop)(kind, title, body, cx);
    }
}

pub(crate) fn your_move(game: &OngoingGame, cx: &mut App) {
    if let Some(alerts) = alerts(cx) {
        (alerts.your_move)(game, cx);
    }
}

pub(crate) fn challenge(id: &str, title: &str, body: &str, cx: &mut App) {
    if let Some(alerts) = alerts(cx) {
        (alerts.challenge)(id, title, body, cx);
    }
}
