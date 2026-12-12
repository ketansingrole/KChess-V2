//! The frontends call the core with typed calls, never by a method's name.

use super::*;

/// The files that call the core by a method's name as text: its plumbing, which sends what a
/// typed call (`kchess_contracts::calls`) names.
const NAMED_CALLS: [&str; 2] = ["apps/gpui/src/core.rs", "apps/cli/src/core.rs"];

/// The files that may also send a method whose name is only known as the program runs: the
/// command line's `call` command sends the method the person names.
const NAMED_AT_RUN_TIME: [&str; 1] = ["apps/cli/src/main.rs"];

/// Each shipped frontend call of a core method by its name (`.call("library", …)`, or a name in
/// a variable, `.call(method, …)`), whatever its line breaks, as `path: what`.
fn named_calls(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if is_test_file(path) || NAMED_CALLS.contains(&path.as_str()) {
            continue;
        }
        let packed: String = shipped(text)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        for call in [".call(", ".call_now("] {
            for (at, _) in packed.match_indices(call) {
                let rest = &packed[at + call.len()..];
                let named = match rest.strip_prefix('"') {
                    Some(literal) => format!("`{}`", literal.split('"').next().unwrap_or_default()),
                    None if NAMED_AT_RUN_TIME.contains(&path.as_str()) => continue,
                    None => format!(
                        "the method named in `{}`",
                        rest.split([',', ')']).next().unwrap_or_default()
                    ),
                };
                found.push(format!(
                    "{path}: calls {named} by name; declare it in `core_api!` \
                     (crates/kchess-contracts/src/core_api.rs) and send its typed call with \
                     `request`"
                ));
            }
        }
    }
    found
}

#[test]
fn the_frontends_call_the_core_with_typed_calls() {
    let mut files = Vec::new();
    for dir in frontends() {
        sources_under(&root(), dir, &mut files).expect("the frontends' sources");
    }
    let found = named_calls(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}
