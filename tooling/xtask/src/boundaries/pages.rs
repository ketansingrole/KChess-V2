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
