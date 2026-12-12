use std::path::PathBuf;

use gpui_kit::{App, Context, Div, Global, Subscription, Window};
use kchess_contracts::types::SettingsFields;

use crate::SettingsPage;
use crate::theme::Palette;

#[derive(Clone, Copy)]
pub struct Updater {
    pub card: fn(about: Div, settings: &SettingsFields, palette: &Palette, cx: &App) -> Div,
    pub can_check: fn(&App) -> bool,
}

pub(crate) type Follow = fn(&mut Context<SettingsPage>) -> Vec<Subscription>;

#[derive(Clone, Copy, Default)]
pub struct Host {
    pub version: Option<fn() -> String>,
    pub install_path: Option<fn() -> Option<PathBuf>>,
    pub tray_shown: Option<fn(&App) -> bool>,
    pub tray_unavailable: Option<fn(&App) -> Option<String>>,
    pub updater: Option<Updater>,
    pub follow: Option<Follow>,
    pub open_privacy: Option<fn(&mut Window, &mut App)>,
    pub quit: Option<fn(&mut App)>,
}

impl Global for Host {}

fn host(cx: &App) -> Host {
    cx.try_global::<Host>().copied().unwrap_or_default()
}

pub(crate) fn version(cx: &App) -> String {
    host(cx).version.map_or_else(
        || env!("CARGO_PKG_VERSION").to_string(),
        |version| version(),
    )
}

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
