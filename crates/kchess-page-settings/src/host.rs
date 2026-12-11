//! What Settings shows of the app that holds it, which only the app has: its updater (which
//! replaces the app, `apps/gpui/src/updates.rs`), its menu bar or tray icon
//! (`apps/gpui/src/background.rs`), its release's version and the folder it is installed in. The
//! app sets them as it starts (`cx.set_global(Host { … })`); without it (this crate's tests)
//! Settings shows no updater, no icon, and its own crate's version.

use std::path::PathBuf;

use gpui_kit::{App, Context, Div, Global, Subscription, Window};
use kchess_contracts::types::SettingsFields;

use crate::SettingsPage;
use crate::theme::Palette;

/// Settings → Updates as the app's updater draws it.
#[derive(Clone, Copy)]
pub struct Updater {
    /// This version and its update's state, the update's next step and its error, over `about`
    /// (About's links), as a card.
    pub card: fn(about: Div, settings: &SettingsFields, palette: &Palette, cx: &App) -> Div,
    /// Whether this installation updates itself: its switches show.
    pub can_check: fn(&App) -> bool,
}

/// Subscriptions to what Settings follows of the app (`Host::follow`).
pub(crate) type Follow = fn(&mut Context<SettingsPage>) -> Vec<Subscription>;

/// What Settings asks of the app, each `None` where no app answers.
#[derive(Clone, Copy, Default)]
pub struct Host {
    /// The release's version, as reports name it.
    pub version: Option<fn() -> String>,
    /// The folder the app is installed in, which Storage measures; read off the main thread.
    pub install_path: Option<fn() -> Option<PathBuf>>,
    /// Whether the menu bar or tray icon shows now.
    pub tray_shown: Option<fn(&App) -> bool>,
    /// Why the icon cannot show, when it was asked to and could not.
    pub tray_unavailable: Option<fn(&App) -> Option<String>>,
    pub updater: Option<Updater>,
    /// What Settings follows of the app, drawn again when any of it changes (the updater, the
    /// icon).
    pub follow: Option<Follow>,
    pub open_privacy: Option<fn(&mut Window, &mut App)>,
    pub quit: Option<fn(&mut App)>,
}

impl Global for Host {}

fn host(cx: &App) -> Host {
    cx.try_global::<Host>().copied().unwrap_or_default()
}

/// The release's version: the app's, or without it this crate's (the workspace's).
pub(crate) fn version(cx: &App) -> String {
    host(cx).version.map_or_else(
        || env!("CARGO_PKG_VERSION").to_string(),
        |version| version(),
    )
}

/// How to find the folder the app is installed in, off the main thread.
pub(crate) fn install_path(cx: &App) -> fn() -> Option<PathBuf> {
    host(cx).install_path.unwrap_or(|| None)
}

pub(crate) fn tray_shown(cx: &App) -> bool {
    host(cx).tray_shown.is_some_and(|shown| shown(cx))
}

pub(crate) fn tray_unavailable(cx: &App) -> Option<String> {
    host(cx)
        .tray_unavailable
        .and_then(|unavailable| unavailable(cx))
}

pub(crate) fn updater(cx: &App) -> Option<Updater> {
    host(cx).updater
}

/// The app's state Settings follows (`Host::follow`).
pub(crate) fn follow(cx: &mut Context<SettingsPage>) -> Vec<Subscription> {
    host(cx).follow.map_or_else(Vec::new, |follow| follow(cx))
}

pub(crate) fn privacy_policy(cx: &App) -> Option<fn(&mut Window, &mut App)> {
    host(cx).open_privacy
}

pub(crate) fn quit(cx: &mut App) {
    if let Some(quit) = host(cx).quit {
        quit(cx);
    }
}
