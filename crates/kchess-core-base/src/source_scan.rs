//! The tests that read the core's own sources for a call it must not make: a raw spawn outside
//! its scope (`tasks`), a clock other than the one tests can stop (`time`). They read this crate
//! and `kchess-core`, which stands on it: both are the core.

use std::path::Path;

/// A source's lines up to its test module, whichever line endings its checkout has.
pub(crate) fn before_tests(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let tests = lines
        .windows(2)
        .position(|pair| pair[0] == "#[cfg(test)]" && pair[1].starts_with("mod tests"));
    lines[..tests.unwrap_or(lines.len())].to_vec()
}

/// Where a line of the core's sources (this crate's and `kchess-core`'s), outside their tests,
/// comments and the files named in `skip`, is `found`: as `path:line`.
pub(crate) fn lines_matching(skip: &[&str], found: impl Fn(&str) -> bool) -> Vec<String> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"));
    let core = crates.join("../kchess-core/src");
    assert!(core.is_dir(), "kchess-core's sources beside this crate's");
    let mut hits = Vec::new();
    let mut folders = vec![crates.join("src"), core];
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
