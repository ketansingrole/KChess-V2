mod apart;
mod beside_board;
mod core_crates;
mod dates;
mod doctests;
mod documents;
mod error_notices;
mod look;
mod messages;
mod no_comments;
mod pages;
mod test_only;
mod tests_last;
mod tls_provider;
mod typed_calls;

use std::path::Path;

use crate::members::APP_SOURCES;
use crate::util::{Result, root, sources_under};

struct Rule {
    needle: &'static str,
    why: &'static str,
    allowed: &'static [&'static str],
}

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
        allowed: &[],
    },
    Rule {
        needle: "kchess_service",
        why: "the app reaches its core through `kchess_client`; `kchess-service` is only in its \
          tests and its build with `embedded-core` (the benchmark), so a use elsewhere compiles \
          in them and breaks the app as it ships (tooling/xtask/src/boundaries.rs)",
        allowed: &[
            "apps/gpui/src/core.rs",
            "apps/cli/src/core.rs",
            "apps/cli/src/main.rs",
        ],
    },
    Rule {
        needle: "reqwest",
        why: "the core owns networking: a frontend asks it by `CoreApi` method, and only the \
          updater and Lichess's pictures make their own requests (tooling/xtask/src/boundaries.rs)",
        allowed: &[
            "crates/kchess-updater/src/download.rs",
            "crates/kchess-page-watch/src/remote_image.rs",
        ],
    },
];

pub(crate) fn is_test_file(path: &str) -> bool {
    path.contains("/e2e/") || path.contains("/tests/") || path.ends_with("/tests.rs")
}

pub(crate) fn shipped(text: &str) -> &str {
    [
        "#[cfg(test)]\nmod tests",
        "#[cfg(test)]\r\nmod tests",
        "#[cfg(test)]\npub(crate) mod tests",
        "#[cfg(test)]\r\npub(crate) mod tests",
    ]
    .iter()
    .filter_map(|marker| text.find(marker))
    .min()
    .map_or(text, |at| &text[..at])
}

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
fn a_test_module_ends_the_shipped_code_with_either_line_ending() {
    for module in ["mod tests", "pub(crate) mod tests"] {
        for newline in ["\n", "\r\n"] {
            let text = format!("fn a() {{}}{newline}#[cfg(test)]{newline}{module} {{}}{newline}");
            assert_eq!(
                shipped(&text),
                format!("fn a() {{}}{newline}"),
                "{module} {newline:?}"
            );
        }
    }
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
