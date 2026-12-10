//! The palette's entries, the groups they are shown in, and their ranking against a query.

use std::rc::Rc;

use gpui_kit::component::Icon;
use gpui_kit::*;
use kchess_ui::text;

use crate::assets::icon;
use crate::pages::settings::Section;
use crate::pages::settings::SectionExt as _;
use crate::pages::{PageCommand, Run};
use crate::quick_pick;

/// What sort of entry a command is, where a list takes some of them alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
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
pub(super) struct Command {
    pub(super) kind: Kind,
    pub(super) id: String,
    pub(super) label: String,
    pub(super) icon: Icon,
    /// Dimmed text after the label.
    pub(super) detail: Option<String>,
    /// Right-aligned state: "On", "Current", "In progress".
    pub(super) hint: Option<String>,
    /// Words that find it but are not shown.
    pub(super) keywords: SharedString,
    /// The keys that run it too, as its chips show them.
    pub(super) kbds: Option<String>,
    pub(super) run: Run,
    /// Switches the palette's mode instead of running.
    pub(super) prefix: Option<&'static str>,
    /// A Settings category's rows, any of which a search may open it at.
    rows: Option<(Section, Vec<&'static str>)>,
}

impl Command {
    pub(super) fn new(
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

    pub(super) fn kind(mut self, kind: Kind) -> Command {
        self.kind = kind;
        self
    }

    pub(super) fn detail(mut self, detail: impl Into<String>) -> Command {
        self.detail = Some(detail.into());
        self
    }

    pub(super) fn hint(mut self, hint: Option<impl Into<String>>) -> Command {
        self.hint = hint.map(Into::into);
        self
    }

    pub(super) fn keywords(mut self, keywords: impl Into<SharedString>) -> Command {
        self.keywords = keywords.into();
        self
    }

    pub(super) fn kbds(mut self, kbds: Option<String>) -> Command {
        self.kbds = kbds;
        self
    }

    /// A page's action or place, run as its page runs it.
    pub(super) fn of(command: PageCommand) -> Command {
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
    pub(super) fn rows(mut self, section: Section, rows: Vec<&'static str>) -> Command {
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
            detail: Some(text::app::settings_2(section.label())),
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
pub(super) struct Group {
    pub(super) label: Option<&'static str>,
    pub(super) items: Vec<(Command, Vec<(usize, usize)>)>,
    pub(super) score: f64,
    /// Its list's place among those searched, which equal scores keep (`Made::Search`).
    pub(super) order: usize,
}

impl Group {
    pub(super) fn at(mut self, order: usize) -> Group {
        self.order = order;
        self
    }
}

pub(super) fn group(label: Option<&'static str>, commands: Vec<Command>) -> Option<Group> {
    (!commands.is_empty()).then(|| Group {
        label,
        items: commands.into_iter().map(|c| (c, Vec::new())).collect(),
        score: 0.,
        order: 0,
    })
}

/// Each command once, in the first group that has it: a page's own setting (Zen mode) is a
/// setting too.
pub(super) fn once_each(groups: Vec<Group>) -> Vec<Group> {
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

pub(super) fn searched(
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
