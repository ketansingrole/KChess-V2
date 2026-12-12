const CORE_CRATES: [&str; 9] = [
    "kchess-core-base",
    "kchess-core-store",
    "kchess-core-lichess",
    "kchess-core-chesscom",
    "kchess-core-voice",
    "kchess-core-gamedb",
    "kchess-core-engine",
    "kchess-core",
    "kchess-service",
];

fn ui_crates_building_the_core(metadata: &serde_json::Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
    let members: std::collections::HashSet<&str> = packages
        .iter()
        .filter_map(|package| package["name"].as_str())
        .collect();
    let built: std::collections::HashMap<&str, Vec<&str>> = packages
        .iter()
        .filter_map(|package| {
            let uses = package["dependencies"]
                .as_array()?
                .iter()
                .filter(|dependency| dependency["kind"].is_null() && dependency["optional"] != true)
                .filter_map(|dependency| dependency["name"].as_str())
                .filter(|name| members.contains(name))
                .collect();
            Some((package["name"].as_str()?, uses))
        })
        .collect();
    let mut found = Vec::new();
    let mut ui: Vec<&str> = built
        .keys()
        .copied()
        .filter(|name| {
            matches!(
                crate::members::role(name),
                crate::members::Role::Ui | crate::members::Role::Page | crate::members::Role::App
            )
        })
        .collect();
    ui.sort_unstable();
    for start in ui {
        let mut paths = vec![vec![start]];
        let mut seen = std::collections::HashSet::from([start]);
        while let Some(path) = paths.pop() {
            let Some(last) = path.last() else { continue };
            if CORE_CRATES.contains(last) {
                found.push(path.join(" → "));
                break;
            }
            for next in built.get(last).into_iter().flatten() {
                if seen.insert(next) {
                    let mut longer = path.clone();
                    longer.push(next);
                    paths.push(longer);
                }
            }
        }
    }
    found
}

#[test]
fn the_crates_the_app_is_built_from_never_build_the_core() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = ui_crates_building_the_core(&metadata);
    assert!(
        found.is_empty(),
        "a UI crate or the app builds the core; name `kchess-client` instead (the app's tests \
         embed one through a dev-dependency, its benchmark through `embedded-core`): {found:?}"
    );
}
