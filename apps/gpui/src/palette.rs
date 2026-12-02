//! The top bar's search box and command palette:
//! ⌘K searches pages and commands, `>` runs commands, `@` finds players, `#` changes settings,
//! `?` explains the prefixes. Results show under the box; ↑/↓ choose, Return runs, Esc closes.

use crate::prefs::ViewPreference;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::assets::icon;
use crate::online::Phase;
use crate::pages::settings::{Quick, Section, Toggle};
use crate::pages::{ActionRole, Page, PageCommand, Run};
use crate::quick_pick::{self, Mode};
use crate::settings::SettingsHandle;
use crate::theme::{Palette, radii};
use crate::widgets;

const RECENT_KEPT: usize = 8;

/// What sort of entry a command is, where a list takes some of them alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Command,
    /// A page, as the sidebar lists it.
    Page,
    /// A category of Settings.
    Section,
    /// Stockfish at a level as Black or a random side: the unsearched list shows each level once.
    OtherSide,
}

/// One entry the palette can run.
#[derive(Clone)]
struct Command {
    kind: Kind,
    id: String,
    label: String,
    icon: Icon,
    /// Dimmed text after the label.
    detail: Option<String>,
    /// Right-aligned state: "On", "Current", "In progress".
    hint: Option<String>,
    /// Words that find it but are not shown.
    keywords: SharedString,
    /// The keys that run it too, as its chips show them.
    kbds: Option<String>,
    run: Run,
    /// Switches the palette's mode instead of running.
    prefix: Option<&'static str>,
    /// A Settings category's rows, any of which a search may open it at.
    rows: Option<(Section, Vec<&'static str>)>,
}

impl Command {
    fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        icon: Icon,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Command {
        Command {
            kind: Kind::Command,
            id: id.into(),
            label: label.into(),
            icon,
            detail: None,
            hint: None,
            keywords: SharedString::default(),
            kbds: None,
            run: Rc::new(run),
            prefix: None,
            rows: None,
        }
    }

    fn kind(mut self, kind: Kind) -> Command {
        self.kind = kind;
        self
    }

    fn detail(mut self, detail: impl Into<String>) -> Command {
        self.detail = Some(detail.into());
        self
    }

    fn hint(mut self, hint: Option<impl Into<String>>) -> Command {
        self.hint = hint.map(Into::into);
        self
    }

    fn keywords(mut self, keywords: impl Into<SharedString>) -> Command {
        self.keywords = keywords.into();
        self
    }

    fn kbds(mut self, kbds: Option<String>) -> Command {
        self.kbds = kbds;
        self
    }

    /// A page's action or place, run as its page runs it.
    fn of(command: PageCommand) -> Command {
        let PageCommand { info, detail, run } = command;
        Command {
            kind: Kind::Command,
            id: info.id.to_string(),
            label: info.label.to_string(),
            icon: icon(info.icon),
            detail: detail.map(|detail| detail.to_string()),
            hint: None,
            keywords: info.keywords.into(),
            kbds: None,
            run,
            prefix: None,
            rows: None,
        }
    }

    /// The category's rows a search finds it by, as its own results.
    fn rows(mut self, section: Section, rows: Vec<&'static str>) -> Command {
        self.rows = Some((section, rows));
        self
    }

    /// A category found by one of its rows rather than its name: the result is that row, named
    /// as Settings names it with the matched letters lit, and it opens the category there.
    fn at_row(&self, text: &str) -> Option<(Command, quick_pick::Match)> {
        let (section, rows) = self.rows.as_ref()?;
        if quick_pick::match_query(text, &self.label, "").is_some() {
            return None;
        }
        let section = *section;
        let (row, found) = rows
            .iter()
            .filter_map(|row| Some((*row, quick_pick::match_query(text, row, "")?)))
            .max_by(|a, b| a.1.score.total_cmp(&b.1.score))?;
        let command = Command {
            label: row.to_string(),
            detail: Some(format!("Settings › {}", section.label())),
            hint: None,
            keywords: SharedString::default(),
            run: Rc::new(move |window, cx| {
                crate::shell::open_settings_at(section, row, window, cx)
            }),
            rows: None,
            ..self.clone()
        };
        Some((command, found))
    }
}

/// A group of results: its heading, and each entry with the ranges of its label to highlight.
#[derive(Clone)]
struct Group {
    label: Option<&'static str>,
    items: Vec<(Command, Vec<(usize, usize)>)>,
    score: f64,
    /// Its list's place among those searched, which equal scores keep (`Made::Search`).
    order: usize,
}

impl Group {
    fn at(mut self, order: usize) -> Group {
        self.order = order;
        self
    }
}

fn group(label: Option<&'static str>, commands: Vec<Command>) -> Option<Group> {
    (!commands.is_empty()).then(|| Group {
        label,
        items: commands.into_iter().map(|c| (c, Vec::new())).collect(),
        score: 0.,
        order: 0,
    })
}

/// Each command once, in the first group that has it: a page's own setting (Zen mode) is a
/// setting too.
fn once_each(groups: Vec<Group>) -> Vec<Group> {
    let mut seen = std::collections::HashSet::new();
    groups
        .into_iter()
        .filter_map(|mut group| {
            group
                .items
                .retain(|(command, _)| seen.insert(command.id.clone()));
            (!group.items.is_empty()).then_some(group)
        })
        .collect()
}

fn searched(
    label: &'static str,
    text: &str,
    commands: Vec<Command>,
    limit: usize,
) -> Option<Group> {
    let mut ranked: Vec<(usize, Command, quick_pick::Match)> = commands
        .into_iter()
        .enumerate()
        .filter_map(|(index, command)| {
            let extra = format!(
                "{} {}",
                command.detail.clone().unwrap_or_default(),
                command.keywords
            );
            let found = quick_pick::match_query(text, &command.label, &extra)?;
            Some(match command.at_row(text) {
                Some((row, at_row)) => (index, row, at_row),
                None => (index, command, found),
            })
        })
        .collect();
    ranked.sort_by(|a, b| b.2.score.total_cmp(&a.2.score).then(a.0.cmp(&b.0)));
    ranked.truncate(limit);
    let score = ranked.first()?.2.score;
    Some(Group {
        label: Some(label),
        items: ranked.into_iter().map(|(_, c, m)| (c, m.ranges)).collect(),
        score,
        order: 0,
    })
}

fn go(page: Page) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| crate::shell::open(page, window, cx)
}

/// A page's own entry, as `places` lists it (and recent entries keep it).
fn page_id(page: Page) -> String {
    format!("page:{page:?}")
}

fn on_off(on: bool) -> Option<String> {
    Some(if on { "On" } else { "Off" }.into())
}

fn current(page: Page, cx: &App) -> Option<String> {
    (crate::shell::current_page(cx) == Some(page)).then(|| "Current".into())
}

/// The pages, in the sidebar's order with Settings last, and the places inside them (their tabs).
fn places(cx: &App) -> Vec<Command> {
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
fn toggles(page: bool, cx: &App) -> impl Iterator<Item = Command> + '_ {
    crate::pages::settings::TOGGLES
        .iter()
        .filter_map(|toggle| Some((toggle, toggle.quick.as_ref()?)))
        .filter(move |(_, quick)| !page || quick.page_key.is_some())
        .map(move |(toggle, quick)| setting(toggle, quick, cx))
}

/// Settings toggles and choices, and the Settings sections.
fn settings_commands(cx: &App) -> Vec<Command> {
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

/// Actions for the page in view, first in command mode, each with the key that also runs it:
/// ⌘C and ⌘N where they copy or start, F where it turns the board, and Z for zen mode on a page
/// it applies to.
fn page_commands(cx: &App) -> Vec<Command> {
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

/// Every command Quick Pick can offer now.
#[cfg(test)]
fn all_commands(cx: &App) -> Vec<Command> {
    [
        places(cx),
        page_commands(cx),
        play_commands(cx),
        app_commands(cx),
        settings_commands(cx),
        player_commands(cx),
    ]
    .concat()
}

/// Every command Quick Pick can offer now, by id and label.
#[cfg(test)]
pub(crate) fn command_ids(cx: &App) -> Vec<(String, String)> {
    all_commands(cx)
        .into_iter()
        .map(|command| (command.id.clone(), command.label.clone()))
        .collect()
}

/// Stockfish at each level and side, online games, a new analysis board.
fn play_commands(cx: &App) -> Vec<Command> {
    let levels: Vec<String> = cx
        .global::<SettingsHandle>()
        .0
        .read(cx)
        .settings
        .core
        .engine_levels
        .iter()
        .filter_map(|level| {
            serde_json::to_value(level)
                .ok()?
                .as_str()
                .map(str::to_string)
        })
        .collect();
    let mut list = Vec::new();
    for level in levels {
        let info = crate::game::engine_level(&level);
        let name = info.map_or(level.clone(), |info| info.label.clone());
        let strength = info
            .and_then(|info| info.elo)
            .map_or("Full strength".to_string(), |elo| format!("~{elo}"));
        for (color, color_label) in [
            ("white", "White"),
            ("black", "Black"),
            ("random", "Random side"),
        ] {
            let level = level.clone();
            list.push(
                Command::new(
                    format!("play:stockfish:{level}:{color}"),
                    format!("Play Stockfish: {name}"),
                    icon("cpu"),
                    move |window, cx| crate::pages::computer::play_level(&level, color, window, cx),
                )
                .kind(if color == "white" {
                    Kind::Command
                } else {
                    Kind::OtherSide
                })
                .detail(format!("{strength} · {color_label}"))
                .keywords("computer bot engine ai"),
            );
        }
    }
    if !crate::accounts::handle(cx).read(cx).connected().is_empty() {
        for (minutes, increment) in [
            (3., 2.),
            (5., 0.),
            (10., 0.),
            (10., 5.),
            (15., 10.),
            (30., 0.),
        ] {
            if !kchess_domain::records::time_control::can_play_online(minutes, increment, false) {
                continue;
            }
            let perf = kchess_domain::records::time_control::perf_for(minutes, increment);
            for rated in [false, true] {
                list.push(
                    Command::new(
                        format!(
                            "play:online:{minutes}+{increment}:{}",
                            if rated { "rated" } else { "casual" }
                        ),
                        format!("Play online: {minutes}+{increment}"),
                        icon("globe"),
                        move |window, cx| {
                            crate::pages::online::play(minutes, increment, rated, window, cx)
                        },
                    )
                    .detail(format!(
                        "{perf} · {}",
                        if rated { "Rated" } else { "Casual" }
                    ))
                    .keywords("lichess seek opponent"),
                );
            }
        }
    }
    list.push(
        Command::new(
            "play:analysis",
            "New analysis board",
            icon("microscope"),
            crate::pages::analysis::new_board,
        )
        .keywords("empty start position"),
    );
    list
}

/// Syncing or connecting Lichess, and the sidebar.
fn app_commands(cx: &App) -> Vec<Command> {
    let connected = !crate::accounts::handle(cx).read(cx).connected().is_empty();
    let sidebar = crate::shell::sidebar_open(cx);
    let mut list = vec![
        if connected {
            Command::new(
                "app:sync",
                "Sync Lichess games",
                icon("refresh-cw"),
                |window, cx| {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.sync(None, window, cx))
                },
            )
            .keywords("download update import")
        } else {
            Command::new(
                "app:connect",
                "Connect Lichess account",
                icon("log-in"),
                |window, cx| {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.connect(window, cx))
                },
            )
            .keywords("sign in login oauth online")
        },
        Command::new(
            "app:sidebar",
            if sidebar {
                "Hide sidebar"
            } else {
                "Show sidebar"
            },
            icon("panel-left"),
            crate::shell::toggle_sidebar,
        )
        .keywords("toggle navigation")
        .kbds(crate::menu::keys(&crate::menu::ToggleSidebar, cx)),
        Command::new(
            "app:shortcuts",
            "Keyboard shortcuts",
            icon("keyboard"),
            crate::shortcuts::open,
        )
        .keywords("keys hotkeys help")
        .kbds(crate::menu::keys(&crate::menu::ShowShortcuts, cx)),
        Command::new(
            "app:whats-new",
            "What's new",
            icon("rocket"),
            crate::whats_new::open,
        )
        .keywords("release notes changelog update version"),
    ];
    // A development build's own: every shared widget in each state.
    #[cfg(debug_assertions)]
    list.push(
        Command::new(
            "dev:gallery",
            "Component gallery",
            icon("palette"),
            crate::gallery::open,
        )
        .keywords("widgets components design system"),
    );
    // Studies' Lichess tab is there only with an account.
    if connected {
        list.push(
            Command::new(
                "studies:lichess",
                "Lichess studies",
                icon("cloud"),
                crate::pages::studies::open_lichess,
            )
            .detail("Studies")
            .keywords("account cloud chapters"),
        );
    }
    list
}

/// Followed players' profiles and challenges.
fn player_commands(cx: &App) -> Vec<Command> {
    let accounts = crate::accounts::handle(cx).read(cx);
    let connected = !accounts.connected().is_empty();
    let mut list = Vec::new();
    for friend in accounts.tracked() {
        let name = friend.username;
        let profile = name.clone();
        list.push(
            Command::new(
                format!("player:{name}"),
                format!("@{name}"),
                icon("user"),
                move |window, cx| crate::pages::players::open_player(&profile, window, cx),
            )
            .detail("Profile")
            .keywords("following friend"),
        );
        if connected {
            for rated in [false, true] {
                let target = name.clone();
                list.push(
                    Command::new(
                        format!(
                            "challenge:{name}:{}",
                            if rated { "rated" } else { "casual" }
                        ),
                        format!("Challenge @{name}"),
                        icon("swords"),
                        move |window, cx| {
                            crate::pages::online::challenge_rated(&target, rated, window, cx)
                        },
                    )
                    .detail(if rated { "Rated" } else { "Casual" })
                    .keywords("play game invite"),
                );
            }
        }
    }
    list
}

/// Something worth returning to, above the recent entries.
fn resume(cx: &App) -> Vec<Command> {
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
fn modes(include_go: bool, cx: &App) -> Vec<Command> {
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
        ("?", "Help", icon("circle-help"), None),
    ];
    rows.into_iter()
        .filter(|(prefix, ..)| (include_go || !prefix.is_empty()) && *prefix != "?")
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
type Pasted = Option<(String, Vec<PageCommand>)>;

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
enum Made {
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
    fn shown(&self, cx: &App) -> Vec<Group> {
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
fn make(query: &str, pasted: &mut Pasted, cx: &App) -> Made {
    #[cfg(test)]
    MADE.set((MADE.get().0 + 1, MADE.get().1));
    let (mode, text) = quick_pick::parse(query);
    match mode {
        Mode::Help => Made::Plain(group(None, modes(true, cx)).into_iter().collect()),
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
        Mode::Players => {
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
        Mode::All if text.is_empty() => {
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
                ]
                .concat(),
                pages,
            }
        }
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
            ]
            .into_iter()
            .flatten()
            .collect(),
        },
    }
}

pub struct CommandPalette {
    input: Entity<InputState>,
    open: bool,
    selected: usize,
    /// The results but the page's commands: made when the query or what they read changes, never
    /// while drawing, so choosing among them with the keys or the pointer makes nothing again.
    made: Made,
    pasted: Pasted,
    /// While open, what the results read: the settings, the accounts, the online game and the
    /// shell. The keys shown beside them and the recent entries change only away from the
    /// palette, which closes it; the page's commands are read as they are shown.
    watching: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

/// The palette, from the shortcuts.
pub struct PaletteHandle(pub Entity<CommandPalette>);

impl Global for PaletteHandle {}

fn placeholder(mode: Mode, open: bool) -> &'static str {
    if !open {
        return "Search";
    }
    match mode {
        Mode::All => "Search pages and commands (type ? for help)",
        Mode::Commands => "Type a command",
        Mode::Players => "Search players you follow, or type a Lichess username",
        Mode::Settings => "Search settings",
        Mode::Help => "Pick how to search",
    }
}

impl CommandPalette {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> CommandPalette {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = vec![cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Focus => {
                    this.open = true;
                    this.refresh(window, cx);
                    cx.notify();
                }
                // Anything else taking the keys closes it, as VS Code's quick pick does.
                InputEvent::Blur => {
                    this.open = false;
                    this.refresh(window, cx);
                    cx.notify();
                }
                // Typing opens it; text cleared on closing does not.
                InputEvent::Change => {
                    this.selected = 0;
                    if input.read(cx).focus_handle(cx).is_focused(window) {
                        this.open = true;
                    }
                    this.refresh(window, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.run_selected(window, cx),
            },
        )];
        CommandPalette {
            input,
            open: false,
            selected: 0,
            made: Made::Plain(Vec::new()),
            pasted: None,
            watching: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    /// After the query or `open` changed: the placeholder and the results for them.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let text = placeholder(quick_pick::parse(&query).0, self.open);
        self.input
            .update(cx, |input, cx| input.set_placeholder(text, window, cx));
        self.make_results(cx);
    }

    /// Make the results for the query and the app as they are now; closed, there are none, and
    /// nothing is watched.
    fn make_results(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            self.made = Made::Plain(Vec::new());
            self.pasted = None;
            self.watching = Vec::new();
            return;
        }
        if self.watching.is_empty() {
            self.watch(cx);
        }
        let query = self.input.read(cx).value().to_string();
        self.made = make(&query, &mut self.pasted, cx);
    }

    /// Something the results read changed while open.
    fn inputs_changed(&mut self, cx: &mut Context<Self>) {
        self.make_results(cx);
        cx.notify();
    }

    /// Watch what the results read, for as long as the palette is open.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let settings = cx.global::<SettingsHandle>().0.clone();
        let accounts = crate::accounts::handle(cx);
        let online = crate::online::handle(cx);
        self.watching = vec![
            cx.observe(&settings, |this, _, cx| this.inputs_changed(cx)),
            cx.observe(&accounts, |this, _, cx| this.inputs_changed(cx)),
            cx.observe(&online, |this, _, cx| this.inputs_changed(cx)),
        ];
        let palette = cx.weak_entity();
        self.watching.extend(crate::shell::observe_shell(
            move |cx| {
                palette.update(cx, Self::inputs_changed).ok();
            },
            cx,
        ));
    }

    /// ⌘K, or ⇧⌘P with `>`: open with `prefix` typed.
    pub fn show(&mut self, prefix: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.selected = 0;
        let prefix = prefix.to_string();
        self.input.update(cx, |input, cx| {
            input.set_value(prefix, window, cx);
            input.focus(window, cx);
        });
        self.refresh(window, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.selected = 0;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        window.blur(cx);
        self.refresh(window, cx);
        cx.notify();
    }

    /// The results shown now, closed none.
    fn shown(&self, cx: &App) -> Vec<Group> {
        if self.open {
            self.made.shown(cx)
        } else {
            Vec::new()
        }
    }

    /// The results, in the order they are shown.
    fn entries(&self, cx: &App) -> Vec<Command> {
        self.shown(cx)
            .into_iter()
            .flat_map(|group| group.items.into_iter().map(|(command, _)| command))
            .collect()
    }

    fn run_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        let command = entries
            .get(self.selected.min(entries.len().saturating_sub(1)))
            .cloned();
        if let Some(command) = command {
            self.run(command, window, cx);
        }
    }

    fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prefix) = command.prefix {
            self.show(prefix, window, cx);
            return;
        }
        let recent = crate::prefs::get(cx)
            .palette_recent
            .clone()
            .unwrap_or_default();
        crate::prefs::set(
            cx,
            ViewPreference::PaletteRecent(Some(quick_pick::push_recent(
                &recent,
                &command.id,
                RECENT_KEPT,
            ))),
        );
        self.close(window, cx);
        let run = command.run.clone();
        window.defer(cx, move |window, cx| run(window, cx));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if self.open => {
                self.close(window, cx);
                cx.stop_propagation();
            }
            "down" => {
                let count = self.entries(cx).len();
                if count > 0 {
                    self.selected = (self.selected + 1) % count;
                }
                cx.stop_propagation();
                cx.notify();
            }
            "up" => {
                let count = self.entries(cx).len();
                if count > 0 {
                    self.selected = (self.selected + count - 1) % count;
                }
                cx.stop_propagation();
                cx.notify();
            }
            // Backspace on an empty mode drops back to plain search.
            "backspace" => {
                let query = self.input.read(cx).value().to_string();
                if query.chars().count() == 1 && quick_pick::parse(&query).0 != Mode::All {
                    self.input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.refresh(window, cx);
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }
}

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let open = self.open;
        let query = self.input.read(cx).value().to_string();
        let groups = self.shown(cx);
        let count: usize = groups.iter().map(|g| g.items.len()).sum();
        let selected = self.selected.min(count.saturating_sub(1));
        let (_, text) = quick_pick::parse(&query);
        let mut index = 0usize;
        let results = open.then(|| {
            let sections: Vec<AnyElement> = groups
                .iter()
                .enumerate()
                .map(|(at_group, group)| {
                    let heading = group.label.map(|label| {
                        div()
                            .px(px(12.))
                            .pt(px(6.))
                            .pb(px(4.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text_muted)
                            .child(label)
                    });
                    let items: Vec<AnyElement> = group
                        .items
                        .iter()
                        .map(|(command, ranges)| {
                            let command = command.clone();
                            let at = index;
                            index += 1;
                            let chosen = at == selected;
                            let run = command.clone();
                            h_flex()
                                .id(("palette-item", at))
                                .test_support()
                                .role(Role::Button)
                                .aria_label(command.label.clone())
                                .aria_selected(chosen)
                                .gap(px(8.))
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(radii::BOX)
                                .text_size(px(13.))
                                .when(chosen, |row| {
                                    row.bg(crate::theme::tint(palette.primary, 12.))
                                })
                                .cursor_pointer()
                                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                    if this.selected != at {
                                        this.selected = at;
                                        cx.notify();
                                    }
                                }))
                                // Down, not click: the box loses the focus (and closes) before a click lands.
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.run(run.clone(), window, cx)
                                    }),
                                )
                                .child(command.icon.clone().size(px(16.)).text_color(if chosen {
                                    palette.primary
                                } else {
                                    palette.text_muted
                                }))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(8.))
                                        .child(div().flex_none().child(widgets::highlighted(
                                            command.label.clone(),
                                            ranges,
                                            &palette,
                                        )))
                                        .children(command.detail.map(|detail| {
                                            div()
                                                .text_size(px(12.))
                                                .text_color(palette.dimmed)
                                                .truncate()
                                                .child(detail)
                                        })),
                                )
                                .children(command.hint.map(|hint| {
                                    div()
                                        .text_size(px(12.))
                                        .text_color(palette.dimmed)
                                        .child(hint)
                                }))
                                .when_some(command.kbds, |row, keys| {
                                    row.child(kbd(&keys, &palette))
                                })
                                .into_any_element()
                        })
                        .collect();
                    // A rule between groups.
                    v_flex()
                        .py(px(4.))
                        .when(at_group > 0, |group| {
                            group.border_t_1().border_color(palette.border)
                        })
                        .children(heading)
                        .children(items)
                        .into_any_element()
                })
                .collect();
            let empty = sections.is_empty();
            let list = v_flex()
                .id("palette-results")
                .min_h_0()
                .flex_shrink_1()
                .overflow_y_scroll()
                .px(px(4.))
                .border_t_1()
                .border_color(palette.border)
                .when(empty, |list| {
                    list.child(
                        div()
                            .py(px(24.))
                            .text_center()
                            .text_size(px(13.))
                            .text_color(palette.text_muted)
                            .child(format!("No results for “{text}”")),
                    )
                })
                .children(sections);
            let hint = |keys: &'static str, label: &'static str| {
                h_flex().gap(px(4.)).child(kbd(keys, &palette)).child(label)
            };
            let footer = h_flex()
                .flex_none()
                .flex_wrap()
                .gap_x(px(14.))
                .gap_y(px(4.))
                .px(px(12.))
                .py(px(6.))
                .border_t_1()
                .border_color(palette.border)
                .text_size(px(11.))
                .text_color(palette.text_muted)
                .child(hint("↑ ↓", "navigate"))
                .child(hint("↵", "open"))
                .child(hint("esc", "close"))
                .child(
                    h_flex()
                        .ml_auto()
                        .gap(px(4.))
                        .child(kbd(">", &palette))
                        .child("commands")
                        .child(kbd("@", &palette))
                        .child("players")
                        .child(kbd("#", &palette))
                        .child("settings"),
                );
            (list, footer)
        });
        let shortcut = !open && window.viewport_size().width >= px(560.);
        let input = self.input.clone();
        let field = h_flex()
            .flex_none()
            .h(px(32.))
            .px(px(12.))
            .gap(px(8.))
            .when(!open, |field| field.cursor_pointer())
            // A picture pasted here, which the box cannot hold: its board opens in the editor.
            .capture_action(cx.listener(
                |this, _: &gpui_kit::component::input::Paste, window, cx| {
                    crate::slow_calls::call("the clipboard");
                    let item = cx.read_from_clipboard();
                    let text = item
                        .as_ref()
                        .and_then(|item| item.text())
                        .unwrap_or_default();
                    if !text.trim().is_empty() {
                        return;
                    }
                    if let Some(bytes) = item.as_ref().and_then(crate::links::clipboard_picture) {
                        cx.stop_propagation();
                        this.close(window, cx);
                        crate::links::open_picture(bytes, window, cx);
                    }
                },
            ))
            // A press anywhere on the closed box opens it, the icon and shortcut included.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !open {
                    input.update(cx, |input, cx| input.focus(window, cx));
                }
            })
            .child(
                icon("search")
                    .size(px(16.))
                    .flex_none()
                    .text_color(palette.dimmed),
            )
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .flex_1()
                    .h(px(32.))
                    .px_0()
                    .text_size(px(13.))
                    .aria_label("Search pages and commands"),
            )
            .when_some(
                shortcut
                    .then(|| crate::menu::keys(&crate::menu::Search, cx))
                    .flatten(),
                |field, keys| field.child(kbd(&keys, &palette)),
            );
        // One bordered box, the input on top; open, it grows down over the
        // page with the results and keys beneath, up to 560px.
        let tall = (window.viewport_size().height - px(16.)).min(px(560.));
        let panel = v_flex()
            .id("palette-panel")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border_accented)
            .bg(if open && palette.dark {
                palette.elevated
            } else {
                palette.bg
            })
            .overflow_hidden()
            .when(!open, |panel| {
                panel.hover(|style| style.bg(palette.elevated))
            })
            .when(open, |panel| {
                panel
                    .max_h(tall)
                    .occlude()
                    .shadow(vec![BoxShadow {
                        color: hsla(0., 0., 0., 0.35),
                        offset: point(px(0.), px(18.)),
                        blur_radius: px(40.),
                        spread_radius: px(-12.),
                        inset: false,
                    }])
                    // A press beside it closes it too, where nothing takes the focus (the
                    // title bar's empty sides); a press that does is left to `Blur`.
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        let input = this.input.clone();
                        cx.defer_in(window, move |this, window, cx| {
                            if this.open && input.read(cx).focus_handle(cx).is_focused(window) {
                                this.close(window, cx);
                            }
                        });
                    }))
            })
            .child(field)
            .when_some(results, |panel, (list, footer)| {
                panel.child(list).child(footer)
            });
        div()
            .relative()
            .w_full()
            .h(px(32.))
            .capture_key_down(cx.listener(Self::key))
            // Drawn after the page, so the open results lie over it.
            .child(deferred(panel).with_priority(1))
    }
}

/// A shortcut's keys as chips.
pub(crate) fn kbd(keys: &str, palette: &Palette) -> impl IntoElement {
    h_flex()
        .flex_none()
        .gap(px(2.))
        .children(keys.split(' ').map(|key| {
            h_flex()
                .h(px(20.))
                .min_w(px(20.))
                .px(px(4.))
                .justify_center()
                .rounded(radii::SMALL)
                .border_1()
                .border_color(palette.border_accented)
                .bg(palette.bg)
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.highlighted)
                .child(key.to_uppercase())
        }))
}

pub fn init(window: &mut Window, cx: &mut App) -> Entity<CommandPalette> {
    let palette = cx.new(|cx| CommandPalette::new(window, cx));
    cx.set_global(PaletteHandle(palette.clone()));
    palette
}
