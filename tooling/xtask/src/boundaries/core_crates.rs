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

#[test]
fn a_ui_crate_reaching_the_core_is_named_with_its_path() {
    let package = |name: &str, dependencies: serde_json::Value| serde_json::json!({ "name": name, "dependencies": dependencies });
    let normal = |name: &str| serde_json::json!({ "name": name, "kind": null, "optional": false });
    let metadata = serde_json::json!({ "packages": [
        package("kchess-ui-board", serde_json::json!([normal("kchess-ui-app")])),
        package("kchess-ui-app", serde_json::json!([
            normal("kchess-client"),
            // Optional, and a test's: neither is built with the crate.
            { "name": "kchess-core", "kind": null, "optional": true },
            { "name": "kchess-service", "kind": "dev", "optional": false },
        ])),
        package("kchess-client", serde_json::json!([])),
        package("kchess-core", serde_json::json!([])),
        package("kchess-service", serde_json::json!([normal("kchess-core")])),
    ]});
    assert!(ui_crates_building_the_core(&metadata).is_empty());

    let metadata = serde_json::json!({ "packages": [
        package("kchess-ui-board", serde_json::json!([normal("kchess-ui-app")])),
        package("kchess-ui-app", serde_json::json!([normal("kchess-service")])),
        package("kchess-service", serde_json::json!([normal("kchess-core")])),
        package("kchess-core", serde_json::json!([])),
    ]});
    assert_eq!(
        ui_crates_building_the_core(&metadata),
        [
            "kchess-ui-app → kchess-service",
            "kchess-ui-board → kchess-ui-app → kchess-service"
        ]
    );

    // What the core's services stand on is the core too: a UI crate reaching for its clock or its
    // network built it.
    let metadata = serde_json::json!({ "packages": [
        package("kchess-ui-app", serde_json::json!([normal("kchess-client")])),
        package("kchess-client", serde_json::json!([normal("kchess-core-base")])),
        package("kchess-core-base", serde_json::json!([])),
    ]});
    assert_eq!(
        ui_crates_building_the_core(&metadata),
        ["kchess-ui-app → kchess-client → kchess-core-base"]
    );

    // The app is held to it too: it embeds a core only through a dev-dependency (its tests) or an
    // optional one (its benchmark's `embedded-core`), never one it always builds (2026-12-03: it named
    // `kchess-core` and `kchess-service`, and shipped the core twice).
    let app = |service: serde_json::Value| {
        serde_json::json!({ "packages": [
            package("kchess-gpui", serde_json::json!([
                normal("kchess-client"),
                service,
                { "name": "kchess-core", "kind": "dev", "optional": false },
            ])),
            package("kchess-client", serde_json::json!([])),
            package("kchess-service", serde_json::json!([normal("kchess-core")])),
            package("kchess-core", serde_json::json!([])),
        ]})
    };
    let optional = serde_json::json!({ "name": "kchess-service", "kind": null, "optional": true });
    assert!(ui_crates_building_the_core(&app(optional)).is_empty());
    assert_eq!(
        ui_crates_building_the_core(&app(normal("kchess-service"))),
        ["kchess-gpui → kchess-service"]
    );
}
