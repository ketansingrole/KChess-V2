//! A page crate links into another page through `kchess_ui_nav::link`, never by naming its crate.

/// Each page crate (`members::Role::Page`) that depends on another, as `from → to`.
/// Opening another page goes through `kchess_ui_nav::link::Link`, and what two pages draw alike sits
/// in a UI crate (`kchess_ui_board::game_rows`, `kchess_ui_data::database_target`): naming another page's crate rebuilt the
/// page after every edit to the other and kept them from building side by side (2026-12-03:
/// Home named History, Puzzles and Practice; Database, Studies and Practice named one each; Watch
/// named Database). What two pages work out alike is a rule in `kchess-domain`: Home's Today's
/// practice counts the repertoires' due lines with `training::repertoire_lines`, as Practice does.
fn page_crates_naming_another(metadata: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        if crate::members::role(name) != crate::members::Role::Page {
            continue;
        }
        for dependency in package["dependencies"].as_array().into_iter().flatten() {
            let Some(used) = dependency["name"].as_str() else {
                continue;
            };
            if dependency["kind"].is_null()
                && crate::members::role(used) == crate::members::Role::Page
            {
                found.push(format!("{name} → {used}"));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn no_page_crate_names_another() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = page_crates_naming_another(&metadata);
    assert!(
        found.is_empty(),
        "a page crate names another; follow a `kchess_ui_nav::link::Link` instead: {found:?}"
    );
}

