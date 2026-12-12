use std::path::Path;

const TESTS_HELPERS: &str = "kchess-core-testkit";

pub(crate) fn before_tests(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let tests = lines
        .windows(2)
        .position(|pair| pair[0] == "#[cfg(test)]" && pair[1].starts_with("mod tests"));
    lines[..tests.unwrap_or(lines.len())].to_vec()
}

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

pub(crate) fn lines_matching(skip: &[&str], found: impl Fn(&str) -> bool) -> Vec<String> {
    matching(skip, false, found)
}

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
