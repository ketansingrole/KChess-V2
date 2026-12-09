//! The architecture boundaries of the frontends' shipped code, checked as a test (CI runs it in
//! `check` and in every `gpui` job; `cargo nextest run -p xtask boundaries` runs it alone).
//!
//! The app and the CLI talk to the core by `CoreApi` method name, and read its errors and log
//! levels from `kchess-contracts`. The command line can embed a core through `kchess-service`, and
//! the app's tests and benchmark (`embedded-core`) can, and the compiler alone cannot keep the
//! rest of their code from reaching into it. This test does: no frontend names `kchess_core`
//! outside its tests, only the files that start the core name `kchess_service`, the shipped app
//! builds no core crate at all, and only the updater and the picture loader make HTTP requests
//! of their own (`reqwest`). Tests (the app's `e2e`, `tests.rs` files and inline test modules)
//! may name anything.
//!
//! It also holds the app's rules of look that span every page (spinners, named selects, corners,
//! steady clocks), which no test of one page can see.
//!
//! And it keeps the documents true to the tree: every path they name exists, and
//! ARCHITECTURE.md's map lists every crate.

mod apart;
mod beside_board;
mod core_crates;
mod doctests;
mod documents;
mod error_notices;
mod http;
mod look;
mod messages;
mod no_comments;
mod pages;
mod test_only;
mod tests_last;
mod typed_calls;

use std::path::Path;

use crate::members::APP_SOURCES;
use crate::util::{Result, root, sources_under};

/// What only some files of the frontends may name.
struct Rule {
    /// The text that marks a use.
    needle: &'static str,
    /// Why, as the failure says it.
    why: &'static str,
    /// The files, from the repository root, that may name it.
    allowed: &'static [&'static str],
}

/// The frontends' sources, searched from the repository root: the app's, its updater's (a crate
/// of its own, `kchess-updater`) and the CLI's.
const FRONTENDS: [&str; 14] = [
    APP_SOURCES[0],
    APP_SOURCES[1],
    APP_SOURCES[2],
    APP_SOURCES[3],
    APP_SOURCES[4],
    APP_SOURCES[5],
    APP_SOURCES[6],
    APP_SOURCES[7],
    APP_SOURCES[8],
    APP_SOURCES[9],
    APP_SOURCES[10],
    APP_SOURCES[11],
    "crates/kchess-updater/src",
    "apps/cli/src",
];

const RULES: [Rule; 3] = [
    Rule {
        needle: "kchess_core",
        why: "frontends call the core by `CoreApi` method name and read `CoreError` and `Level` from \
          `kchess_contracts`; only the files that start, configure or host the core name \
          `kchess_core` (tooling/xtask/src/boundaries.rs)",
        // The app starts its core through `kchess-client` (and, for its tests and benchmark,
        // `kchess_service::embed`); the command line through `kchess-service`. Neither names it.
        allowed: &[],
    },
    Rule {
        needle: "kchess_service",
        why: "the app reaches its core through `kchess_client`; `kchess-service` is only in its \
          tests and its build with `embedded-core` (the benchmark), so a use elsewhere compiles \
          in them and breaks the app as it ships (tooling/xtask/src/boundaries.rs)",
        allowed: &[
            // The app's core in its own process, behind `embedded-core` (`embed`).
            "apps/gpui/src/core.rs",
            // The command line serves or embeds the core through it.
            "apps/cli/src/core.rs",
            "apps/cli/src/main.rs",
        ],
    },
    Rule {
        needle: "reqwest",
        why: "the core owns networking: a frontend asks it by `CoreApi` method, and only the \
          updater and Lichess's pictures make their own requests (tooling/xtask/src/boundaries.rs)",
        allowed: &[
            // The update feed and installers: the app replaces itself, which a core it may be
            // sharing with other windows cannot do for it. No login is sent.
            "crates/kchess-updater/src/download.rs",
            // Pictures Lichess serves (broadcast covers), from its image hosts only, drawn by the
            // app straight from the bytes. No login is sent.
            "crates/kchess-page-watch/src/remote_image.rs",
        ],
    },
];

/// Whether `path` holds only tests, which may name anything.
pub(crate) fn is_test_file(path: &str) -> bool {
    path.contains("/e2e/") || path.contains("/tests/") || path.ends_with("/tests.rs")
}

/// The shipped part of a source file: what comes before its inline test module, which is last
/// (`every_test_module_comes_after_the_code`). A Windows checkout ends its lines with CRLF.
pub(crate) fn shipped(text: &str) -> &str {
    ["#[cfg(test)]\nmod tests", "#[cfg(test)]\r\nmod tests"]
        .iter()
        .filter_map(|marker| text.find(marker))
        .min()
        .map_or(text, |at| &text[..at])
}

/// Each use of a rule's needle outside its allowed files, as `path:line: why`.
fn offences(rule: &Rule, files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if is_test_file(path) || rule.allowed.contains(&path.as_str()) {
            continue;
        }
        for (index, line) in shipped(text).lines().enumerate() {
            if line.contains(rule.needle) {
                found.push(format!(
                    "{path}:{}: names `{}`: {}",
                    index + 1,
                    rule.needle,
                    rule.why
                ));
            }
        }
    }
    found
}

/// Every rule's offences in `repo`'s frontends.
fn check_in(repo: &Path) -> Result {
    let mut files = Vec::new();
    for dir in FRONTENDS {
        sources_under(repo, dir, &mut files)?;
    }
    let found: Vec<String> = RULES
        .iter()
        .flat_map(|rule| offences(rule, &files))
        .collect();
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} use(s) across an architecture boundary:\n{}",
            found.len(),
            found.join("\n")
        ))
    }
}

const RULE: Rule = Rule {
    needle: "kchess_core",
    why: "a reason",
    allowed: &["apps/gpui/src/core.rs"],
};

fn file(path: &str, text: &str) -> (String, String) {
    (path.to_string(), text.to_string())
}

#[test]
fn the_frontends_keep_their_boundaries() {
    if let Err(failure) = check_in(&root()) {
        panic!("{failure}");
    }
}

#[test]
fn a_use_outside_the_allowed_files_is_named_with_its_line() {
    let files = [
        file("apps/gpui/src/core.rs", "use kchess_core::Core;\n"),
        file(
            "apps/gpui/src/page.rs",
            "use x;\nlet a = kchess_core::app_store();\n",
        ),
    ];
    assert_eq!(
        offences(&RULE, &files),
        ["apps/gpui/src/page.rs:2: names `kchess_core`: a reason"]
    );
}

/// 2026-12-03: the app builds `kchess-service` only in its tests and with `embedded-core`, which
/// clippy's run turns on (`bench`), so a use outside `core.rs` compiles there and breaks only the
/// app as it ships.
#[test]
fn the_app_names_the_service_only_where_it_starts_the_core() {
    let rule = &RULES[1];
    assert_eq!(rule.needle, "kchess_service");
    let files = [
        file("apps/gpui/src/core.rs", "kchess_service::embed()\n"),
        file("apps/cli/src/core.rs", "use kchess_service::Layout;\n"),
        file("apps/gpui/src/e2e/mod.rs", "kchess_service::embed()\n"),
        file(
            "apps/gpui/src/profile.rs",
            "fn a() {}\nlet l = kchess_service::Layout::current();\n",
        ),
    ];
    let found = offences(rule, &files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("apps/gpui/src/profile.rs:2: names `kchess_service`"),
        "{found:?}"
    );
}

#[test]
fn the_contracts_types_are_read_from_the_contracts() {
    let files = [file(
        "apps/gpui/src/page.rs",
        "use kchess_contracts::Level;\nlog(kchess_core::Level::Warn);\n",
    )];
    assert_eq!(
        offences(&RULE, &files),
        ["apps/gpui/src/page.rs:2: names `kchess_core`: a reason"]
    );
}

#[test]
fn tests_may_name_anything() {
    let files = [
        file("apps/gpui/src/e2e/puzzles.rs", "kchess_core::puzzles\n"),
        file("apps/gpui/src/updates/tests.rs", "kchess_core::loopback\n"),
        file("apps/cli/src/tests/play.rs", "kchess_core::env\n"),
        file(
            "apps/gpui/src/page.rs",
            "fn shown() {}\n#[cfg(test)]\nmod tests {\n    use kchess_core::env;\n}\n",
        ),
    ];
    assert!(offences(&RULE, &files).is_empty());
    assert!(!is_test_file("apps/gpui/src/e2e.rs"));
    assert!(!is_test_file("apps/gpui/src/latests.rs"));
}

#[test]
fn only_code_before_the_test_module_ships() {
    assert_eq!(shipped("a\n#[cfg(test)]\nmod tests {}\n"), "a\n");
    let helper = "a\n#[cfg(test)]\nfn helper() {}\n";
    assert_eq!(shipped(helper), helper);
    // As a Windows checkout has it.
    assert_eq!(shipped("a\r\n#[cfg(test)]\r\nmod tests {}\r\n"), "a\r\n");
}

#[test]
fn a_repository_that_crosses_a_boundary_fails() {
    let repo = std::env::temp_dir().join(format!("kchess-boundaries-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    for dir in FRONTENDS {
        std::fs::create_dir_all(repo.join(dir).join("pages")).unwrap();
    }
    std::fs::write(
        repo.join("apps/gpui/src/pages/tests.rs"),
        "use kchess_core::Core;\n",
    )
    .unwrap();
    std::fs::write(repo.join("apps/gpui/src/notes.txt"), "kchess_core\n").unwrap();
    assert_eq!(check_in(&repo), Ok(()));

    std::fs::write(
        repo.join("apps/gpui/src/pages/home.rs"),
        "kchess_core::env::var(\"X\");\n",
    )
    .unwrap();
    let failure = check_in(&repo).unwrap_err();
    assert!(
        failure.starts_with("1 use(s) across an architecture boundary"),
        "{failure}"
    );
    assert!(
        failure.contains("apps/gpui/src/pages/home.rs:1: names `kchess_core`"),
        "{failure}"
    );
    std::fs::remove_dir_all(&repo).unwrap();

    let missing =
        std::env::temp_dir().join(format!("kchess-boundaries-none-{}", std::process::id()));
    assert!(check_in(&missing).is_err());
}
