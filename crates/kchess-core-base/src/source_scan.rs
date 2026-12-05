//! The tests that read the core's own sources for a call it must not make: a raw spawn outside
//! its scope (`tasks`), a clock other than the one tests can stop (`time`), a network that is not
//! its host's or a body read without a limit (`net`). They read every crate of the core: this
//! one, `kchess-core` and the services between them (`kchess-core-*`), found by name so a crate
//! split off later is read too.

use std::path::Path;

/// A source's lines up to its test module, whichever line endings its checkout has.
pub(crate) fn before_tests(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let tests = lines
        .windows(2)
        .position(|pair| pair[0] == "#[cfg(test)]" && pair[1].starts_with("mod tests"));
    lines[..tests.unwrap_or(lines.len())].to_vec()
}

/// The source folders of the core's crates: every `kchess-core` and `kchess-core-*` beside this
/// one.
pub(crate) fn core_sources() -> Vec<std::path::PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder");
    let mut folders: Vec<_> = std::fs::read_dir(crates)
        .expect("the crates")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name == "kchess-core" || name.starts_with("kchess-core-"))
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
            for (number, line) in before_tests(&text).iter().enumerate() {
                let line = line.trim_start();
                if !line.starts_with("//") && found(line) {
                    hits.push(format!("{}:{}", path.display(), number + 1));
                }
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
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
    }
}
