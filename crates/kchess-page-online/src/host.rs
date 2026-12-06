//! The alerts the live game raises, which only the app shows: a system notification with its
//! own buttons (Accept and Decline for a challenge, a move typed back for "your move") and the
//! page each kind leads to (`apps/gpui/src/notifications`). The app sets them as it starts
//! (`cx.set_global(Alerts { … })`); without it (this crate's tests) nothing is alerted.

use gpui_kit::{App, Global};
use kchess_contracts::types::{NotificationKind, OngoingGame};

/// How the app alerts the player about the live game, as Settings allow.
#[derive(Clone, Copy)]
pub struct Alerts {
    /// An alert of `kind`: its title and body.
    pub desktop: fn(kind: NotificationKind, title: &str, body: &str, cx: &mut App),
    /// A correspondence game became your move.
    pub your_move: fn(game: &OngoingGame, cx: &mut App),
    /// A challenge `id` arrived for one of the accounts: its title and body.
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
