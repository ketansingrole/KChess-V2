//! The results made for what is typed, kept while choosing among them.

use gpui_kit::*;

use super::actions::{app_commands, help_commands, play_commands, player_commands};
use super::command::{Command, Group, Kind, group, once_each, searched};
use super::pages::{go, modes, page_commands, page_id, places, resume};
use super::settings::settings_commands;
use crate::assets::icon;
use crate::pages::{Page, PageCommand};
use crate::quick_pick::{self, Mode};

#[cfg(test)]
thread_local! {
    static MADE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// How many times the palette made its groups, and classified pasted text, on this thread.
#[cfg(test)]
pub(crate) fn made() -> (usize, usize) {
    MADE.get()
}

/// The text last read as pasted, and what it opens.
pub(super) type Pasted = Option<(String, Vec<PageCommand>)>;

/// What pasted `text` opens, read once for each text: numbered moves are parsed as a whole game.
fn pasted_commands(last: &mut Pasted, text: &str) -> Vec<PageCommand> {
    if let Some((read, commands)) = last
        && read == text
    {
        return commands.clone();
    }
    #[cfg(test)]
    MADE.set((MADE.get().0, MADE.get().1 + 1));
    let commands = crate::links::pasted(text);
    *last = Some((text.to_string(), commands.clone()));
    commands
}

/// The results made for what is typed, all but the page's own commands: those are read from the
/// page each time the results are shown (`Made::shown`). A page's commands may follow any model
/// it holds (the analysis board's study bar), and the palette is drawn again whenever a model it
/// read while drawing changes, so they are never out of date; the rest is made only when the
/// query or what it reads changes, and reused while choosing among the results.
pub(super) enum Made {
    /// Groups with none of the page's commands: help, settings, players.
    Plain(Vec<Group>),
    /// Command mode with nothing typed: the page's commands, then these.
    PageThen(Vec<Group>),
    /// Command mode: the page's commands found by `text`, then these, each command once.
    FoundPageThen(String, Vec<Group>),
    /// Nothing typed: the modes and the games to resume, the recent entries found among every
    /// command, then the pages.
    Home {
        modes: Option<Group>,
        resume: Vec<Command>,
        recent: Vec<String>,
        /// Every command, the page's aside: the places before them and the rest after.
        places: Vec<Command>,
        rest: Vec<Command>,
        pages: Vec<Command>,
    },
    /// Typed: what is pasted, then every list found by `text`, the page's commands among them,
    /// the best first; each command once.
    Search {
        text: String,
        pasted: Option<Group>,
        results: Vec<Group>,
    },
}

impl Made {
    /// The results as shown, the page's commands as they are now.
    pub(super) fn shown(&self, cx: &App) -> Vec<Group> {
        match self {
            Made::Plain(groups) => groups.iter().map(Clone::clone).collect(),
            Made::PageThen(groups) => group(Some("This page"), page_commands(cx))
                .into_iter()
                .chain(groups.iter().map(Clone::clone))
                .collect(),
            Made::FoundPageThen(text, groups) => once_each(
                searched("This page", text, page_commands(cx), 8)
                    .into_iter()
                    .chain(groups.iter().map(Clone::clone))
                    .collect(),
            ),
            Made::Home {
                modes,
                resume,
                recent,
                places,
                rest,
                pages,
            } => {
                let all = [places.clone(), page_commands(cx), rest.clone()].concat();
                let recent: Vec<Command> = recent
                    .iter()
                    .filter_map(|id| all.iter().find(|c| c.id == *id).cloned())
                    .filter(|c| !resume.iter().any(|r| r.id == c.id))
                    .take(6)
                    .enumerate()
                    .map(|(index, command)| {
                        if index == 0 && command.hint.is_none() {
                            command.hint(Some("recently used"))
                        } else {
                            command
                        }
                    })
                    .collect();
                let had_recent = !recent.is_empty();
                [
                    modes.clone(),
                    group(None, resume.clone()),
                    group(None, recent),
                    group(if had_recent { Some("Pages") } else { None }, pages.clone()),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
            Made::Search {
                text,
                pasted,
                results,
            } => {
                let mut results: Vec<Group> = results
                    .iter()
                    .map(Clone::clone)
                    .chain(searched("This page", text, page_commands(cx), 8).map(|g| g.at(1)))
                    .collect();
                // Equal scores keep the lists' order: the page's commands after the places.
                results.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.order.cmp(&b.order)));
                // A pasted position or game link is what was meant: its actions come first.
                once_each(pasted.iter().map(Clone::clone).chain(results).collect())
            }
        }
    }
}

/// The palette's results for what is typed, all but the page's commands (`Made`); `pasted` keeps
/// the pasted text last read.
pub(super) fn make(query: &str, pasted: &mut Pasted, cx: &App) -> Made {
    #[cfg(test)]
    MADE.set((MADE.get().0 + 1, MADE.get().1));
    let (mode, text) = quick_pick::parse(query);
    match mode {
        Mode::Help if text.is_empty() => Made::Plain(
            [
                group(None, modes(true, cx)),
                group(Some("Help"), help_commands(false)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Mode::Help => Made::Plain(
            searched("Help", text, help_commands(true), 14)
                .into_iter()
                .collect(),
        ),
        Mode::Commands if text.is_empty() => Made::PageThen(
            [
                group(
                    Some("Play"),
                    play_commands(cx)
                        .into_iter()
                        .filter(|c| c.kind != Kind::OtherSide)
                        .collect(),
                ),
                group(Some("App"), app_commands(cx)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Mode::Commands => Made::FoundPageThen(
            text.to_string(),
            [
                searched("Play", text, play_commands(cx), 12),
                searched("App", text, app_commands(cx), 8),
                searched("Settings", text, settings_commands(cx), 8),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Mode::Settings if text.is_empty() => {
            let all = settings_commands(cx);
            let (sections, toggles): (Vec<Command>, Vec<Command>) =
                all.into_iter().partition(|c| c.kind == Kind::Section);
            Made::Plain(
                [
                    group(Some("Quick settings"), toggles),
                    group(Some("Settings pages"), sections),
                ]
                .into_iter()
                .flatten()
                .collect(),
            )
        }
        Mode::Settings => Made::Plain(
            searched("Settings", text, settings_commands(cx), 20)
                .into_iter()
                .collect(),
        ),
        Mode::Players => players_made(text, cx),
        Mode::All if text.is_empty() => home_made(cx),
        Mode::All => Made::Search {
            text: text.to_string(),
            pasted: group(
                Some("Pasted"),
                pasted_commands(pasted, text)
                    .into_iter()
                    .map(Command::of)
                    .collect(),
            ),
            // In the order the lists are searched: the page's commands, second, are added as shown.
            results: [
                searched("Go to", text, places(cx), 8).map(|g| g.at(0)),
                searched("Play", text, play_commands(cx), 8).map(|g| g.at(2)),
                searched("Commands", text, app_commands(cx), 8).map(|g| g.at(3)),
                searched("Settings", text, settings_commands(cx), 8).map(|g| g.at(4)),
                searched("Following", text, player_commands(cx), 8).map(|g| g.at(5)),
                searched("Help", text, help_commands(false), 3).map(|g| g.at(6)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        },
    }
}

/// The players followed, or a username looked up on Lichess.
fn players_made(text: &str, cx: &App) -> Made {
    let players = player_commands(cx);
    let mut out = Vec::new();
    let none = players.is_empty();
    if text.is_empty() {
        out.extend(group(Some("Following"), players));
        if none {
            out.extend(group(
                None,
                vec![Command::new(
                    page_id(Page::Players),
                    "Type a Lichess username to look it up",
                    icon("user-search"),
                    go(Page::Players),
                )],
            ));
        }
    } else {
        out.extend(searched("Following", text, players, 12));
        let name = text.trim_start_matches('@').to_string();
        out.extend(group(
            None,
            vec![Command::new(
                format!("lookup:{text}"),
                format!("Look up “{text}” on Lichess"),
                icon("user-search"),
                move |window, cx| crate::pages::players::open_player(&name, window, cx),
            )],
        ));
    }
    Made::Plain(out)
}

/// The palette before anything is typed: the modes, the game to resume, recent and places.
fn home_made(cx: &App) -> Made {
    let places = places(cx);
    let pages: Vec<Command> = places
        .iter()
        .filter(|c| c.kind == Kind::Page)
        .cloned()
        .collect();
    Made::Home {
        modes: group(None, modes(false, cx)),
        resume: resume(cx),
        recent: crate::prefs::get(cx)
            .palette_recent
            .clone()
            .unwrap_or_default(),
        places,
        rest: [
            play_commands(cx),
            app_commands(cx),
            settings_commands(cx),
            player_commands(cx),
            help_commands(false),
        ]
        .concat(),
        pages,
    }
}
