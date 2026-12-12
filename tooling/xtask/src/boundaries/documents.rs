use super::*;

const DOCUMENTED: [&str; 6] = [
    "crates/", "apps/", "tooling/", "docs/", ".github/", ".config/",
];

const GENERATED: [&str; 1] = ["apps/gpui/dist/"];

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

fn documents() -> Vec<(String, String)> {
    let root = root();
    let mut documents = Vec::new();
    for folder in [root.clone(), root.join("docs"), root.join("docs/adr")] {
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
