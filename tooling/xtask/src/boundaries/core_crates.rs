//! The crates the app is built from never build the core.

/// The core's crates. A UI crate holds its core through `kchess-client`; one that built these
/// rebuilt after every edit to the core (2026-11-20: ten did, through `kchess-ui-app` naming
/// `kchess-service`, which ran their builds and tests again for 91 of the core's 221 commits that
/// month that touched no frontend). Only their tests may, through `real-core`; `test-support`'s
/// scripted core builds none.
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

/// Each UI crate, or the app, that builds a core crate through the members it always depends on
/// (not an optional dependency, a test's, or a build script's), as the path it takes. The app
/// runs its core in the `kchess-service` beside it: one that linked the core shipped it twice
/// (2026-12-03: 75,141 of the debug app's 220,542 symbols were the core's, all of them also in
/// the service), and relinked after every edit to the core.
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

