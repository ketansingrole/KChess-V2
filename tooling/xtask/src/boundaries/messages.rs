//! An error's message is for people; its cause goes to the log.

use super::*;

/// Each `CoreError::new(format!(…))` in the shipped code of `files` whose message names the
/// failure it was made from (`{cause}`, `{error}`, `{err}`, `{e}`), and each
/// `CoreError::new(cause.to_string())` that makes the failure the whole message, as `path:line`.
/// That cause is
/// a library's wording (`expected value at line 1 column 1`, `Permission denied (os error 13)`),
/// shown to a player mid-sentence; `CoreError::wrap(message, cause)` keeps the plain words in the
/// message and the cause in `detail`, which the log prints.
fn causes_in_messages(files: &[(String, String)]) -> Vec<String> {
    const CAUSES: [&str; 8] = [
        "{cause}", "{cause:", "{error}", "{error:", "{err}", "{err:", "{e}", "{e:",
    ];
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let text = shipped(text);
        for (at, _) in text.match_indices("CoreError::new(") {
            let call = &text[at + "CoreError::new(".len()..];
            let named = match call.strip_prefix("format!(") {
                Some(format) => {
                    let format = &format[..format.find("))").unwrap_or(format.len())];
                    CAUSES.iter().any(|cause| format.contains(cause))
                }
                None => ["cause", "error", "err", "e"]
                    .iter()
                    .any(|cause| call.starts_with(&format!("{cause}.to_string())"))),
            };
            if named {
                let line = text[..at].matches('\n').count() + 1;
                found.push(format!("{path}:{line}"));
            }
        }
    }
    found
}

#[test]
fn no_error_message_holds_its_cause() {
    let repo = root();
    let mut files = Vec::new();
    for dir in ["apps", "crates"] {
        sources_under(&repo, dir, &mut files).unwrap();
    }
    let found = causes_in_messages(&files);
    assert!(
        found.is_empty(),
        "errors whose message holds their cause; use CoreError::wrap: {found:?}"
    );
}

#[test]
fn a_cause_in_a_message_is_found_with_its_line() {
    let files = [
        file(
            "a.rs",
            "fn f() {}\nlet e = CoreError::new(format!(\n    \"Could not read {path}: {cause}\"\n));\n",
        ),
        file("b.rs", "CoreError::new(format!(\"No user {name}.\"))\n"),
        file(
            "c.rs",
            "CoreError::wrap(format!(\"Could not read {path}.\"), cause)\n",
        ),
        file(
            "d.rs",
            "x\n.map_err(|cause| CoreError::new(cause.to_string()))\n",
        ),
        file("e.rs", "CoreError::new(reason.to_string())\n"),
    ];
    assert_eq!(causes_in_messages(&files), ["a.rs:2", "d.rs:2"]);
}
