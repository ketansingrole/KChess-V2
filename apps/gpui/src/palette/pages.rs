//! The pages and the places in them, the page's own commands, the game to resume and the modes.

use gpui_kit::component::Icon;
use gpui_kit::*;

use super::command::{Command, Kind};
use super::settings::toggles;
use crate::assets::icon;
use crate::online::Phase;
use crate::pages::{ActionRole, Page};

pub(super) fn go(page: Page) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| crate::shell::open(page, window, cx)
}

/// A page's own entry, as `places` lists it (and recent entries keep it).
pub(super) fn page_id(page: Page) -> String {
    format!("page:{page:?}")
}

fn current(page: Page, cx: &App) -> Option<String> {
    (crate::shell::current_page(cx) == Some(page)).then(|| "Current".into())
}

/// The pages, in the sidebar's order with Settings last, and the places inside them (their tabs).
pub(super) fn places(cx: &App) -> Vec<Command> {
    Page::all()
        .map(|page| {
            let info = page.info();
            Command::new(page_id(page), info.label, icon(info.icon), go(page))
                .kind(Kind::Page)
                .keywords(info.keywords)
                .kbds(
                    crate::pages::opened_by(page)
                        .and_then(|action| crate::menu::keys(action.as_ref(), cx)),
                )
                .hint(current(page, cx))
        })
        .chain(crate::pages::places(cx).into_iter().map(Command::of))
        .collect()
}

/// Actions for the page in view, first in command mode, each with the key that also runs it:
/// ⌘C and ⌘N where they copy or start, F where it turns the board, and Z for zen mode on a page
/// it applies to.
pub(super) fn page_commands(cx: &App) -> Vec<Command> {
    let own_settings = crate::shell::zen_page(cx).then(|| toggles(true, cx));
    own_settings
        .into_iter()
        .flatten()
        .chain(crate::shell::page_commands(cx).into_iter().map(|command| {
            let keys = match command.info.role {
                Some(ActionRole::Copy) => crate::menu::keys(&gpui_kit::component::input::Copy, cx),
                Some(ActionRole::New) => crate::menu::keys(&crate::menu::New, cx),
                Some(ActionRole::Flip) => crate::menu::keys(&crate::menu::FlipBoard, cx),
                None => None,
            };
            Command::of(command).kbds(keys)
        }))
        .collect()
}

/// The page's keys beside its commands, by id (`page_commands`).
#[cfg(test)]
pub(crate) fn page_command_keys(cx: &App) -> Vec<(String, String)> {
    page_commands(cx)
        .into_iter()
        .filter_map(|command| Some((command.id.clone(), command.kbds?)))
        .collect()
}

/// Something worth returning to, above the recent entries.
pub(super) fn resume(cx: &App) -> Vec<Command> {
    let online = crate::online::handle(cx).read(cx);
    let mut list = Vec::new();
    if online.phase == Phase::Playing && crate::shell::current_page(cx) != Some(Page::Online) {
        list.push(
            Command::new(
                "resume:online",
                "Return to your online game",
                icon("globe"),
                go(Page::Online),
            )
            .hint(Some("In progress")),
        );
    }
    list
}

/// The prefixes, as rows that switch the mode.
pub(super) fn modes(include_go: bool, cx: &App) -> Vec<Command> {
    let rows: [(&'static str, &str, Icon, Option<String>); 5] = [
        (
            "",
            "Go to page",
            icon("arrow-right"),
            crate::menu::keys(&crate::menu::Search, cx),
        ),
        (
            ">",
            "Run a command",
            icon("terminal"),
            crate::menu::keys(&crate::menu::Commands, cx),
        ),
        ("@", "Find a player", icon("at-sign"), None),
        ("#", "Change a setting", icon("sliders-horizontal"), None),
        ("?", "Search help", icon("circle-help"), None),
    ];
    rows.into_iter()
        .filter(|(prefix, ..)| {
            (include_go || !prefix.is_empty()) && !(include_go && *prefix == "?")
        })
        .map(|(prefix, label, glyph, kbds)| {
            let mut command = Command::new(format!("mode:{prefix}"), label, glyph, |_, _| {});
            if !prefix.is_empty() {
                command = command.detail(prefix);
            }
            command.prefix = Some(prefix);
            command.kbds(kbds)
        })
        .collect()
}
