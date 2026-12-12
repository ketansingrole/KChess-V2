use gpui_kit::App;
use kchess_ui::text::{self, Language};

use crate::prefs::{self, Preferences, ViewPreference};

pub fn chosen(cx: &App) -> Option<Language> {
    prefs::get(cx)
        .interface_language
        .as_deref()
        .and_then(Language::of_tag)
}

pub fn choose(language: Option<Language>, cx: &mut App) {
    prefs::set(
        cx,
        ViewPreference::InterfaceLanguage(language.map(|language| language.tag().to_string())),
    );
}

pub fn follow(cx: &mut App, changed: impl Fn(&mut App) + 'static) {
    let mut shown = chosen(cx);
    apply(shown, cx, &changed);
    cx.observe_global::<Preferences>(move |cx| {
        let now = chosen(cx);
        if now != shown {
            shown = now;
            apply(now, cx, &changed);
        }
    })
    .detach();
}

fn apply(chosen: Option<Language>, cx: &mut App, changed: &impl Fn(&mut App)) {
    if text::follow(chosen) {
        kchess_ui::direction::follow_language(cx);
        changed(cx);
        kchess_ui::relabel::announce(cx);
        cx.refresh_windows();
    }
}
