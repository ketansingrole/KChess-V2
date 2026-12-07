//! Settings toggles and choices, and the Settings categories.

use gpui_kit::*;

use super::command::{Command, Kind};
use crate::assets::icon;
use crate::pages::settings::{Quick, Section, Toggle};
use crate::settings::SettingsHandle;

fn on_off(on: bool) -> Option<String> {
    Some(if on { "On" } else { "Off" }.into())
}

/// A yes/no setting, as its Settings row names it.
fn setting(toggle: &'static Toggle, quick: &'static Quick, cx: &App) -> Command {
    let (on, set) = (toggle.on, toggle.set);
    let settings = &cx.global::<SettingsHandle>().0.read(cx).settings;
    Command::new(
        format!("setting:{}", quick.id),
        toggle.label(),
        icon(quick.icon),
        move |_, cx| crate::settings::change(cx, move |settings| set(settings, !on(settings))),
    )
    .keywords(quick.keywords)
    .hint(on_off(on(settings)))
    .kbds(quick.page_key.and_then(|keys| keys(cx)))
}

/// The toggles Quick Pick offers; `page` the settings of the page in view alone.
pub(super) fn toggles(page: bool, cx: &App) -> impl Iterator<Item = Command> + '_ {
    crate::pages::settings::TOGGLES
        .iter()
        .filter_map(|toggle| Some((toggle, toggle.quick.as_ref()?)))
        .filter(move |(_, quick)| !page || quick.page_key.is_some())
        .map(move |(toggle, quick)| setting(toggle, quick, cx))
}

/// Settings toggles and choices, and the Settings sections.
pub(super) fn settings_commands(cx: &App) -> Vec<Command> {
    let settings = cx.global::<SettingsHandle>().0.read(cx).settings.clone();
    let front = &settings.frontend;
    let mut list: Vec<Command> = crate::pages::settings::APPEARANCES
        .into_iter()
        .map(|(appearance, label, glyph)| {
            Command::new(
                format!("setting:appearance:{appearance:?}"),
                format!("Appearance: {label}"),
                icon(glyph),
                move |_, cx| {
                    crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
                },
            )
            .keywords("theme mode color scheme")
            .hint((front.appearance == appearance).then_some("Current"))
        })
        .collect();
    list.extend(toggles(false, cx));
    for (mode, label) in crate::pages::settings::COORDINATES {
        list.push(
            Command::new(
                format!("setting:coordinates:{mode:?}"),
                format!("Coordinates: {label}"),
                icon("table-cell-center"),
                move |_, cx| crate::settings::change(cx, move |s| s.frontend.coordinates = mode),
            )
            .keywords("board labels files ranks")
            .hint((front.coordinates == mode).then_some("Current")),
        );
    }
    for section in Section::ALL {
        list.push(
            Command::new(
                format!("settings:{section:?}"),
                section.label(),
                section.icon(),
                move |window, cx| crate::shell::open_settings(section, window, cx),
            )
            .kind(Kind::Section)
            .detail("Settings")
            .hint(
                (section == Section::Updates)
                    .then(|| crate::updates::client_version(&crate::updates::current_version())),
            )
            .keywords(crate::pages::settings::section_keywords(section))
            .rows(section, searched_rows(section)),
        );
    }
    list
}

/// The rows that find a Settings category as their own results: all but the toggles ⌘K offers
/// itself, whose result switches them.
fn searched_rows(section: Section) -> Vec<&'static str> {
    crate::pages::settings::section_rows(section)
        .into_iter()
        .filter(|title| {
            !crate::pages::settings::TOGGLES
                .iter()
                .any(|toggle| toggle.title == *title && toggle.quick.is_some())
        })
        .collect()
}
