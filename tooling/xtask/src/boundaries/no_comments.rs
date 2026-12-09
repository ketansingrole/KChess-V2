use super::*;
use crate::comments;

#[test]
fn comments_only_ever_go() {
    let repo = root();
    let files = comments::sources(&repo).unwrap();
    assert!(files.len() > 100, "only {} sources found", files.len());
    let baseline = std::fs::read_to_string(repo.join(comments::BASELINE)).unwrap();
    let drift = comments::drift(
        &comments::parse_baseline(&baseline).unwrap(),
        &comments::counts(&files),
    );
    assert!(
        drift.risen.is_empty(),
        "Rust code carries no comments (tooling/xtask/src/boundaries/no_comments.rs): say it in a \
         name, a type or a test, file the shortcut as an issue, or record the decision in \
         docs/adr/ (the /delete-comment skill). Only `// SAFETY:`, `/// # Safety` and \
         `// gpui-lints: allow(…)` stay. More than tooling/xtask/comment-baseline.txt allows: \
         {:#?}",
        drift.risen
    );
    assert!(
        drift.fallen.is_empty(),
        "comments were removed: run `cargo xtask comment-baseline` so \
         tooling/xtask/comment-baseline.txt keeps them out: {:#?}",
        drift.fallen
    );
}
