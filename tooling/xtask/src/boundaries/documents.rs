//! The documents describe the repository as it is.

use super::*;

/// The folders a document may name a path under, from the repository root.
const DOCUMENTED: [&str; 6] = [
    "crates/", "apps/", "tooling/", "docs/", ".github/", ".config/",
];

/// Build output a document names that is never checked in (`apps/gpui/dist/` is written by
/// `cargo xtask package`).
const GENERATED: [&str; 1] = ["apps/gpui/dist/"];

/// Every path a document names in backticks under `DOCUMENTED` (a `:line` or `::item` after it
/// read off), as `document:line: path`, where `exists` says it is not there.
fn missing_paths(documents: &[(String, String)], exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for (document, text) in documents {
        for (number, line) in text.lines().enumerate() {
            for named in line.split('`').skip(1).step_by(2) {
                let path = named.split(':').next().unwrap_or_default();
                let path_like = path
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_./-".contains(c));
                if !path_like
                    || !DOCUMENTED.iter().any(|folder| path.starts_with(folder))
                    || GENERATED.iter().any(|folder| path.starts_with(folder))
                {
                    continue;
                }
                if !exists(path.trim_end_matches('/')) {
                    found.push(format!("{document}:{}: {path}", number + 1));
                }
            }
        }
    }
    found
}

/// The repository's documents: the Markdown at its root and in `docs/`.
fn documents() -> Vec<(String, String)> {
    let root = root();
    let mut documents = Vec::new();
    for folder in [root.clone(), root.join("docs")] {
        for entry in std::fs::read_dir(&folder).expect("the documents' folder") {
            let path = entry.expect("an entry").path();
            if path.extension().is_some_and(|extension| extension == "md") {
                let name = path.strip_prefix(&root).expect("under the root");
                let text = std::fs::read_to_string(&path).expect("a document");
                documents.push((name.display().to_string(), text));
            }
        }
    }
    documents
}

/// A path the documents name still exists: 2026-12-03 found two pointing at files that had moved
/// (`apps/gpui/src/online.rs`, `apps/gpui/src/studies.rs`), which sent a reader looking in vain.
#[test]
fn the_documents_name_paths_that_exist() {
    let root = root();
    let found = missing_paths(&documents(), |path| root.join(path).exists());
    assert!(
        found.is_empty(),
        "documents name paths that are not there; point them at where the code is now:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_missing_path_is_found_and_the_rest_are_not() {
    let documents = [file(
        "docs/a.md",
        "See `crates/a/src/lib.rs:12` and `crates/a/src/gone.rs`.\n\
         Not paths: `cargo xtask check`, `kchess_core::net`, `apps/gpui/dist/KChess.app`,\n\
         `crates/a/`, `README.md`, `tooling/x/src/{a,b}.rs`.\n",
    )];
    let exists = |path: &str| matches!(path, "crates/a/src/lib.rs" | "crates/a");
    assert_eq!(
        missing_paths(&documents, exists),
        ["docs/a.md:1: crates/a/src/gone.rs"]
    );
}

/// ARCHITECTURE.md's map lists every crate under `crates/` (as `  name/`): 2026-12-03 it was
/// missing the three the app gained in November.
#[test]
fn the_architecture_map_lists_every_crate() {
    let root = root();
    let map = std::fs::read_to_string(root.join("ARCHITECTURE.md")).expect("ARCHITECTURE.md");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).expect("crates/") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if path.join("Cargo.toml").exists() && !map.contains(&format!("\n  {name}/")) {
            missing.push(name.to_string());
        }
    }
    missing.sort();
    assert!(
        missing.is_empty(),
        "ARCHITECTURE.md's map is missing crates: {missing:?}"
    );
}
