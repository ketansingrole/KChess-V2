use crate::Version;

pub const FILE: &str = "apps/gpui/WHATS_NEW.md";
pub const NEXT: &str = "apps/gpui/whats-new";
pub const NEXT_README: &str = "README.md";
pub const UNRELEASED: &str = "Unreleased";
pub(crate) const MAX_ITEM: usize = 280;
pub(crate) const MAX_SUMMARY: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Added,
    Changed,
    Fixed,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Added, Kind::Changed, Kind::Fixed];

    pub fn heading(self) -> &'static str {
        match self {
            Kind::Added => "Added",
            Kind::Changed => "Changed",
            Kind::Fixed => "Fixed",
        }
    }

    fn of(heading: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.heading().eq_ignore_ascii_case(heading.trim()))
    }
}

pub(crate) fn next_item(name: &str, text: &str) -> Result<(Kind, String), String> {
    let kind = name
        .strip_suffix(".md")
        .and_then(|stem| stem.rsplit_once('.'))
        .filter(|(stem, _)| !stem.is_empty())
        .and_then(|(_, group)| {
            Kind::ALL
                .into_iter()
                .find(|kind| kind.heading().to_lowercase() == group)
        })
        .ok_or_else(|| {
            format!(
                "{NEXT}/{name} should be named <name>.added.md, <name>.changed.md or \
                 <name>.fixed.md."
            )
        })?;
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(format!(
            "{NEXT}/{name} is empty: write the item's sentence in it."
        ));
    }
    if lines.iter().any(|line| line.starts_with('#'))
        || lines.iter().skip(1).any(|line| line.starts_with("- "))
    {
        return Err(format!(
            "{NEXT}/{name} holds more than one item: give each item a file of its own, its group \
             in its name."
        ));
    }
    let sentence = lines.join(" ");
    let sentence = sentence.strip_prefix("- ").unwrap_or(&sentence);
    Ok((kind, format!("- {sentence}")))
}

pub fn with_next(notes: &str, next: &[(&str, &str)]) -> Result<String, Vec<String>> {
    if next.is_empty() {
        return Ok(notes.to_string());
    }
    let mut next: Vec<(&str, &str)> = next.to_vec();
    next.sort_by_key(|(name, _)| *name);
    let mut problems = Vec::new();
    let mut added: Vec<(Kind, String)> = Vec::new();
    for (name, text) in next {
        match next_item(name, text) {
            Ok(item) => added.push(item),
            Err(problem) => problems.push(problem),
        }
    }
    let heading = format!("## {UNRELEASED}");
    let lines: Vec<&str> = notes.lines().collect();
    let Some(start) = lines.iter().position(|line| line.trim_end() == heading) else {
        problems.push(format!(
            "{FILE} has no `{heading}` section for the next release."
        ));
        return Err(problems);
    };
    let end = lines
        .iter()
        .skip(start + 1)
        .position(|line| line.starts_with("## "))
        .map_or(lines.len(), |offset| start + 1 + offset);
    let mut summary: Vec<&str> = Vec::new();
    let mut loose: Vec<String> = Vec::new();
    let mut grouped: [Vec<String>; 3] = Default::default();
    let mut group: Option<Kind> = None;
    let mut in_items = false;
    for line in lines.get(start + 1..end).unwrap_or_default() {
        let trimmed = line.trim();
        if let Some(name) = line.strip_prefix("### ") {
            match Kind::of(name) {
                Some(kind) => group = Some(kind),
                None => problems.push(format!(
                    "{UNRELEASED} has a group \"{name}\": list items under Added, Changed or Fixed."
                )),
            }
            in_items = true;
        } else if trimmed.starts_with("- ") {
            in_items = true;
            match group {
                Some(kind) => bucket(&mut grouped, kind).push(line.to_string()),
                None => loose.push(line.to_string()),
            }
        } else if !in_items {
            summary.push(line);
        } else if !trimmed.is_empty() {
            let last = match group {
                Some(kind) => bucket(&mut grouped, kind).last_mut(),
                None => loose.last_mut(),
            };
            if let Some(last) = last {
                last.push('\n');
                last.push_str(line);
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    for (kind, item) in added {
        bucket(&mut grouped, kind).push(item);
    }
    let mut section = vec![heading.clone(), String::new()];
    let summary = summary.join("\n");
    if !summary.trim().is_empty() {
        section.push(summary.trim().to_string());
        section.push(String::new());
    }
    if !loose.is_empty() {
        section.append(&mut loose);
        section.push(String::new());
    }
    for (kind, items) in Kind::ALL.into_iter().zip(grouped) {
        if items.is_empty() {
            continue;
        }
        section.push(format!("### {}", kind.heading()));
        section.push(String::new());
        section.extend(items);
        section.push(String::new());
    }
    let (before, after) = lines.split_at(start);
    let after = after.get(end - start..).unwrap_or_default();
    let mut out: Vec<String> = before.iter().map(|line| line.to_string()).collect();
    out.extend(section);
    out.extend(after.iter().map(|line| line.to_string()));
    let mut text = out.join("\n");
    if notes.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn bucket(groups: &mut [Vec<String>; 3], kind: Kind) -> &mut Vec<String> {
    let [added, changed, fixed] = groups;
    match kind {
        Kind::Added => added,
        Kind::Changed => changed,
        Kind::Fixed => fixed,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section<'a> {
    pub version: &'a str,
    pub date: Option<&'a str>,
    pub lines: Vec<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Option<Kind>,
    pub title: Option<String>,
    pub text: String,
}

impl Item {
    pub(crate) fn length(&self) -> usize {
        self.title.as_deref().unwrap_or_default().chars().count() + self.text.chars().count()
    }
}

pub fn sections(text: &str) -> Vec<Section<'_>> {
    let mut sections: Vec<Section> = Vec::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let (version, date) = match heading.trim().split_once(' ') {
                Some((version, date)) => (version, Some(date.trim().trim_matches(['(', ')']))),
                None => (heading.trim(), None),
            };
            sections.push(Section {
                version,
                date: date.filter(|date| !date.is_empty()),
                lines: Vec::new(),
            });
        } else if let Some(section) = sections.last_mut() {
            section.lines.push(line);
        }
    }
    sections
}

pub fn section<'a>(text: &'a str, version: &str) -> Option<Section<'a>> {
    sections(text)
        .into_iter()
        .find(|section| section.version == version)
}

impl Section<'_> {
    pub fn release(&self) -> Option<Version> {
        Version::parse(self.version)
    }

    pub fn body(&self) -> String {
        self.lines.join("\n").trim().to_string()
    }

    pub fn summary(&self) -> Option<String> {
        let mut paragraphs: Vec<String> = Vec::new();
        let mut open = false;
        for line in &self.lines {
            let trimmed = line.trim();
            if trimmed.starts_with("- ") || trimmed.starts_with('#') {
                break;
            }
            if trimmed.is_empty() {
                open = false;
            } else if open && let Some(last) = paragraphs.last_mut() {
                last.push(' ');
                last.push_str(&plain(trimmed));
            } else {
                paragraphs.push(plain(trimmed));
                open = true;
            }
        }
        (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
    }

    pub fn grouped(&self) -> bool {
        self.lines.iter().any(|line| line.starts_with("### "))
    }

    fn unknown_groups(&self) -> Vec<&str> {
        self.lines
            .iter()
            .filter_map(|line| line.strip_prefix("### "))
            .filter(|heading| Kind::of(heading).is_none())
            .collect()
    }

    pub fn items(&self) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let mut kind = None;
        for line in &self.lines {
            let trimmed = line.trim();
            if let Some(heading) = line.strip_prefix("### ") {
                kind = Kind::of(heading);
            } else if let Some(item) = trimmed.strip_prefix("- ") {
                items.push(Item {
                    kind,
                    ..item_of(item)
                });
            } else if !trimmed.is_empty()
                && line.starts_with(' ')
                && let Some(item) = items.last_mut()
            {
                item.text.push(' ');
                item.text.push_str(&plain(trimmed));
            }
        }
        items
    }
}

fn item_of(text: &str) -> Item {
    if let Some(rest) = text.strip_prefix("**")
        && let Some((title, text)) = rest.split_once("**")
    {
        let text = text.trim_start_matches([':', '.']).trim();
        return Item {
            kind: None,
            title: Some(plain(title.trim_end_matches(':'))),
            text: plain(text),
        };
    }
    Item {
        kind: None,
        title: None,
        text: plain(text),
    }
}

pub(crate) fn unlink(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (before, after) = rest.split_at(open);
        let after = after.get(1..).unwrap_or_default();
        let Some((label, target)) = after.split_once("](") else {
            break;
        };
        let Some(end) = target.find(')') else {
            break;
        };
        out.push_str(before);
        out.push_str(label);
        rest = target.get(end + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

pub fn plain(text: &str) -> String {
    unlink(text).replace("**", "").replace('`', "")
}

pub fn problems(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut previous: Option<Version> = None;
    for section in sections(text) {
        if let Some(summary) = section.summary()
            && summary.chars().count() > MAX_SUMMARY
        {
            problems.push(format!(
                "{} has a summary over {MAX_SUMMARY} characters: say in a few sentences what the \
                 release is about, and leave the rest to its items.",
                section.version
            ));
        }
        for heading in section.unknown_groups() {
            problems.push(format!(
                "{} has a group \"{heading}\": list items under Added, Changed or Fixed.",
                section.version
            ));
        }
        let grouped = section.grouped();
        for item in section.items() {
            if grouped && item.kind.is_none() {
                problems.push(format!(
                    "{} has an item outside Added, Changed and Fixed: {}",
                    section.version, item.text
                ));
            }
            let length = item.length();
            if length > MAX_ITEM {
                problems.push(format!(
                    "{} has a {length}-character line, over {MAX_ITEM}: keep the few points a \
                     player notices most. {}: {}",
                    section.version,
                    item.title.as_deref().unwrap_or_default(),
                    item.text
                ));
            }
        }
        let Some(release) = section.release() else {
            continue;
        };
        if section.date.is_none() {
            problems.push(format!("{} has no date.", section.version));
        }
        let items = section.items();
        if items.is_empty() {
            problems.push(format!("{} has no items.", section.version));
        }
        for item in items.iter().filter(|item| !grouped && item.title.is_none()) {
            problems.push(format!(
                "{} has an item without a **Title**: {}",
                section.version, item.text
            ));
        }
        if previous.is_some_and(|newer| newer <= release) {
            problems.push(format!(
                "{} is not older than the section above it.",
                section.version
            ));
        }
        previous = Some(release);
    }
    problems
}
