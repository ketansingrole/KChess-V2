//! Rules once written only as prose, checked as tests (CI runs them in `check`;
//! `cargo nextest run -p xtask wording` runs them alone): the repository is Rust alone, the next
//! release's notes are written for players, and the app's text carries no boilerplate.

use std::path::Path;

use crate::members::APP_SOURCES;
use crate::util::{Result, git, root, sources_under};

/// The extensions of the languages the repository dropped for Rust, and Node's manifests.
const NOT_RUST: [&str; 9] = [
    ".js",
    ".mjs",
    ".cjs",
    ".jsx",
    ".ts",
    ".tsx",
    ".mts",
    "package.json",
    "package-lock.json",
];

/// Each tracked file of a JavaScript, TypeScript or Node project, as `path: why`.
fn not_rust(tracked: &str) -> Vec<String> {
    tracked
        .lines()
        .filter(|path| NOT_RUST.iter().any(|end| path.ends_with(end)))
        .map(|path| {
            format!(
                "{path}: KChess is Rust alone (the app, the command line, the core and the \
                 tooling); write it in Rust, under `tooling/xtask` for a script"
            )
        })
        .collect()
}

#[test]
fn the_repository_holds_no_javascript_typescript_or_node() {
    let tracked = git(&root(), &["ls-files"], &[0]).expect("the tracked files");
    let found = not_rust(&tracked);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The groups an item of the next release's notes can be in, by its file's name.
const GROUPS: [&str; 3] = [".added.md", ".changed.md", ".fixed.md"];

/// The longest item the app shows (`kchess_delta::notes`, `MAX_ITEM`).
const MAX_ITEM: usize = 280;

/// Words a player has no reason to know: the notes say what the app does, never how it is built.
/// Matched as whole words, ignoring case.
const DEVELOPER_WORDS: [&str; 22] = [
    "api",
    "apis",
    "benchmark",
    "benchmarks",
    "ci",
    "codebase",
    "crate",
    "crates",
    "enum",
    "gpui",
    "module",
    "modules",
    "pr",
    "refactor",
    "refactored",
    "regression",
    "rust",
    "struct",
    "tooling",
    "xtask",
    "pull",
    "dependency",
];

/// What is wrong with the item in the file `name`, as the failure says it.
fn item_problems(name: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let text = text.trim();
    if !GROUPS.iter().any(|group| name.ends_with(group)) {
        found.push(format!(
            "{name}: name it <name>.added.md (something you can do now), .changed.md (works \
             differently or better) or .fixed.md (went wrong and no longer does)"
        ));
    }
    if text.is_empty() {
        found.push(format!("{name}: is empty; write the item in it"));
    }
    let length = text.chars().count();
    if length > MAX_ITEM {
        found.push(format!(
            "{name}: {length} characters, over {MAX_ITEM}: one plain sentence, two at most"
        ));
    }
    // A sentence ends at a stop followed by a space and a capital, or at the end: "Chess.com"
    // and "lichess.org/fide" end none.
    let chars: Vec<char> = text.chars().collect();
    let sentences = chars
        .iter()
        .enumerate()
        .filter(|(at, c)| {
            matches!(c, '.' | '!' | '?')
                && (*at + 1 == chars.len()
                    || (chars.get(at + 1) == Some(&' ')
                        && chars.get(at + 2).is_some_and(|next| next.is_uppercase())))
        })
        .count();
    if sentences > 2 {
        found.push(format!("{name}: {sentences} sentences; one, two at most"));
    }
    if text.lines().count() > 1 {
        found.push(format!(
            "{name}: more than one line; write the sentence alone"
        ));
    }
    if text.starts_with(['-', '#', '*']) || text.contains("**") {
        found.push(format!(
            "{name}: no list mark, heading or bold title; the sentence alone"
        ));
    }
    if text.contains('`') {
        found.push(format!(
            "{name}: names code; say what a player sees, in the app's own words"
        ));
    }
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
    {
        if DEVELOPER_WORDS.contains(&word.as_str()) {
            found.push(format!(
                "{name}: \"{word}\" is a word for developers; say what the app or a screen now \
                 does, as you would tell a friend who plays chess"
            ));
        }
    }
    found
}

/// The next release's items: each file in `apps/gpui/whats-new/` but its README.
fn next_items(repo: &Path) -> Result<Vec<(String, String)>> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(repo.join("apps/gpui/whats-new")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name == "README.md" {
            continue;
        }
        items.push((
            name,
            std::fs::read_to_string(&path).map_err(|e| e.to_string())?,
        ));
    }
    items.sort();
    Ok(items)
}

#[test]
fn the_next_releases_items_are_written_for_players() {
    let items = next_items(&root()).expect("the next release's items");
    let found: Vec<String> = items
        .iter()
        .flat_map(|(name, text)| item_problems(name, text))
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// Text the app must not show: it explains nothing a player needs to act on .
/// Matched in string literals, ignoring case.
const BOILERPLATE: [&str; 6] = [
    "internet required",
    "requires an internet connection",
    "no account needed",
    "no account required",
    "works offline",
    "nothing is sent",
];

/// The string literals on one line of Rust, roughly: the text between each pair of quotes.
fn literals(line: &str) -> Vec<&str> {
    let code = line.trim_start();
    if code.starts_with("//") {
        return Vec::new();
    }
    line.split('"').skip(1).step_by(2).collect()
}

/// Each line of the app's shipped code that shows boilerplate, as `path:line: why`.
fn boilerplate(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if crate::boundaries::is_test_file(path) {
            continue;
        }
        for (index, line) in crate::boundaries::shipped(text).lines().enumerate() {
            for literal in literals(line) {
                let lower = literal.to_ascii_lowercase();
                if let Some(phrase) = BOILERPLATE.iter().find(|phrase| lower.contains(*phrase)) {
                    found.push(format!(
                        "{path}:{}: shows \"{phrase}\": keep the interface quiet; show connection \
                         or account guidance only when it blocks the current action",
                        index + 1
                    ));
                }
            }
        }
    }
    found
}

#[test]
fn the_app_shows_no_boilerplate() {
    let mut files = Vec::new();
    for dir in APP_SOURCES {
        sources_under(&root(), dir, &mut files).expect("the app's sources");
    }
    let found = boilerplate(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

