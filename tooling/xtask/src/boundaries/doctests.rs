use super::*;

fn doc_code_blocks(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        for (index, line) in text.lines().enumerate() {
            let line = line.trim_start();
            let doc = line
                .strip_prefix("///")
                .or_else(|| line.strip_prefix("//!"));
            if doc.is_some_and(|doc| doc.trim_start().starts_with("```")) {
                found.push(format!("{path}:{}", index + 1));
            }
        }
    }
    found
}

#[test]
fn no_doc_comment_holds_a_doctest() {
    let repo = root();
    let mut files = Vec::new();
    for dir in ["apps", "crates", "tooling"] {
        sources_under(&repo, dir, &mut files).unwrap();
    }
    assert!(files.len() > 100, "only {} sources found", files.len());
    let found = doc_code_blocks(&files);
    assert!(
        found.is_empty(),
        "doctests that check does not run: {found:?}"
    );
}
