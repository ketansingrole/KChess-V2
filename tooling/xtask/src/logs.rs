//! The core never logs a secret or a player's data: no token, password, secret, request body or
//! PGN reaches a `.log(…)` call, by a variable or by `{name}` in its text. Read from the syntax:
//! the words of each log statement of the core's shipped sources, its strings' `{…}` included.

use crate::boundaries::shipped;
use crate::util::{root, sources_under};

/// The names that hold what must never be logged.
const SECRET: [&str; 6] = ["token", "access_token", "password", "secret", "body", "pgn"];

/// The identifiers a statement names: outside strings each word, inside them each `{name}`.
fn names(statement: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut word = String::new();
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = statement.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                '{' => {
                    let mut name = String::new();
                    while let Some(&next) = chars.peek() {
                        if next.is_ascii_alphanumeric() || next == '_' {
                            name.push(next);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    names.push(name);
                }
                _ => {}
            }
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        names.push(std::mem::take(&mut word));
        in_string = c == '"';
    }
    names.push(word);
    names.retain(|name| !name.is_empty());
    names
}

/// Each log statement in `files` that names a secret, as `path:line: why`.
fn secrets_logged(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        let text = shipped(text);
        for (at, _) in text.match_indices(".log(") {
            let end = text[at..].find(';').map_or(text.len(), |end| at + end);
            for name in names(&text[at..end]) {
                if SECRET.contains(&name.as_str()) {
                    found.push(format!(
                        "{path}:{}: logs `{name}`: never log tokens, passwords, secrets, request \
                         bodies or PGNs; log what happened, not what was sent",
                        text[..at].lines().count()
                    ));
                }
            }
        }
    }
    found
}

#[test]
fn the_core_logs_no_secret() {
    let root = root();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).expect("crates/") {
        let name = entry.expect("an entry").file_name();
        let name = name.to_string_lossy();
        if name.starts_with("kchess-core") {
            sources_under(&root, &format!("crates/{name}/src"), &mut files).expect("its sources");
        }
    }
    assert!(!files.is_empty(), "the core's sources");
    let found = secrets_logged(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_secret_in_a_log_is_found_by_variable_or_in_text() {
    let file = |text: &str| vec![("crates/kchess-core/src/a.rs".to_string(), text.to_string())];
    let by_text = "fn a() {\n    host.log(\n        Level::Warn,\n        format!(\"sent {body}\"),\n    );\n}\n";
    assert_eq!(secrets_logged(&file(by_text)).len(), 1);
    let by_variable = "host.log(Level::Debug, token.clone());\n";
    assert_eq!(secrets_logged(&file(by_variable)).len(), 1);
    let fine = "host.log(Level::Debug, format!(\"exited: code={code} \\\"pgn\\\"\"));\n";
    assert_eq!(secrets_logged(&file(fine)), Vec::<String>::new());
    let in_tests = "fn a() {}\n#[cfg(test)]\nmod tests {\n    host.log(Level::Debug, token);\n}\n";
    assert_eq!(secrets_logged(&file(in_tests)), Vec::<String>::new());
}
