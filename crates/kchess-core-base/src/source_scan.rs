//! The tests that read the core's own sources for a call it must not make: a raw spawn outside
//! its scope (`tasks`), a clock other than the one tests can stop (`time`), a network that is not
//! its host's or a body read without a limit (`net`). They read every crate of the core: this
//! one, `kchess-core` and the services between them (`kchess-core-*`), found by name so a crate
//! split off later is read too. Not the core's tests' helpers (`kchess-core-testkit`): test code,
//! which only tests link, as the crates' own `tests` folders are.

use std::path::Path;

/// The crate the core's crates' tests share helpers through: a test helper serves loopback
/// fixtures with `tokio::spawn`, waits on std's clock and locks by hand, as the tests do.
const TESTS_HELPERS: &str = "kchess-core-testkit";

/// A source's lines up to its test module, whichever line endings its checkout has.
pub(crate) fn before_tests(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let tests = lines
        .windows(2)
        .position(|pair| pair[0] == "#[cfg(test)]" && pair[1].starts_with("mod tests"));
    lines[..tests.unwrap_or(lines.len())].to_vec()
}

/// The source folders of the core's crates: every `kchess-core` and `kchess-core-*` beside this
/// one, but the tests' helpers (`TESTS_HELPERS`).
pub(crate) fn core_sources() -> Vec<std::path::PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder");
    let mut folders: Vec<_> = std::fs::read_dir(crates)
        .expect("the crates")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.file_name().to_str().is_some_and(|name| {
                (name == "kchess-core" || name.starts_with("kchess-core-")) && name != TESTS_HELPERS
            })
        })
        .map(|entry| entry.path().join("src"))
        .filter(|src| src.is_dir())
        .collect();
    folders.sort();
    folders
}

/// Where a line of the core's sources (`core_sources`), outside their tests, comments and the
/// files named in `skip`, is `found`: as `path:line`.
pub(crate) fn lines_matching(skip: &[&str], found: impl Fn(&str) -> bool) -> Vec<String> {
    matching(skip, false, found)
}

/// Where a method chain of the core's sources is `found`, as `lines_matching` finds a line: the
/// lines that go on with `.` or `?` (rustfmt puts a long chain's calls one to a line) are read
/// with the line they continue, so `lock()` and the `.await` below it read as one. The chain is
/// found at its first line.
pub(crate) fn chains_matching(skip: &[&str], found: impl Fn(&str) -> bool) -> Vec<String> {
    matching(skip, true, found)
}

fn matching(skip: &[&str], chains: bool, found: impl Fn(&str) -> bool) -> Vec<String> {
    let mut folders = core_sources();
    let mut hits = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("the sources") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if !name.ends_with(".rs")
                || matches!(name, "tests.rs" | "test_host.rs" | "source_scan.rs")
                || skip.contains(&name)
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source");
            for (number, line) in statements(&before_tests(&text), chains) {
                if found(&line) {
                    hits.push(format!("{}:{number}", path.display()));
                }
            }
        }
    }
    hits
}

/// The lines that are not comments, each with its number; with `chains`, a line that goes on
/// with `.` or `?` is joined to the one before it.
fn statements(lines: &[&str], chains: bool) -> Vec<(usize, String)> {
    let mut statements: Vec<(usize, String)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        if line.starts_with("//") {
            continue;
        }
        match statements.last_mut() {
            Some((_, chain)) if chains && (line.starts_with('.') || line.starts_with('?')) => {
                chain.push_str(line);
            }
            _ => statements.push((index + 1, line.to_string())),
        }
    }
    statements
}

#[cfg(test)]
mod tests {
    /// A chain's calls one to a line read as one statement, found at its first line; comments
    /// between them are passed over.
    #[test]
    fn a_chain_reads_as_one_statement() {
        let lines = [
            "let held = self",
            "    .turn",
            "    // its turn",
            "    .lock()",
            "    .await;",
            "let other = 1;",
        ];
        assert_eq!(
            super::statements(&lines, true),
            [
                (1, "let held = self.turn.lock().await;".to_string()),
                (6, "let other = 1;".to_string())
            ]
        );
        assert_eq!(super::statements(&lines, false).len(), 5);
    }

    /// Every crate of the core is read: the guards read only `kchess-core` and this crate after
    /// the store, Lichess, the game databases and the engines became crates of their own
    /// (2026-12-03), so a spawn, a clock or a client there went unseen.
    #[test]
    fn every_crate_of_the_core_is_read() {
        let names: Vec<String> = super::core_sources()
            .iter()
            .filter_map(|src| src.parent()?.file_name()?.to_str().map(str::to_string))
            .collect();
        for name in [
            "kchess-core",
            "kchess-core-base",
            "kchess-core-chesscom",
            "kchess-core-engine",
            "kchess-core-gamedb",
            "kchess-core-lichess",
            "kchess-core-store",
            "kchess-core-voice",
        ] {
            assert!(names.iter().any(|found| found == name), "{name}: {names:?}");
        }
        assert!(!names.iter().any(|found| found == super::TESTS_HELPERS));
    }
}
