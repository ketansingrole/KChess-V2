//! The core's services build side by side where neither needs the other.

/// Core crates that never build another, each with why: what one needs of the other the core
/// (`kchess-core`, over both) hands it as a trait or a closure, so the two build at once and an
/// edit to one rebuilds nothing of the other.
const APART: [(&str, &str, &str); 1] = [(
    "kchess-core-engine",
    "kchess-core-lichess",
    "the engines reach Lichess's engine host through `kchess_core_base::external_engine` and \
     its reviews through `engine::bridge::FetchLichess` (2026-12-04: the engines named Lichess, \
     so they waited for it to build and rebuilt after every edit to it)",
)];

/// Each pair of `APART` whose first builds the second through the members it always depends on
/// (not an optional dependency, a test's, or a build script's), as the path it takes.
fn apart_crates_building_each_other(metadata: &serde_json::Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
    let built: std::collections::HashMap<&str, Vec<&str>> = packages
        .iter()
        .filter_map(|package| {
            let uses = package["dependencies"]
                .as_array()?
                .iter()
                .filter(|dependency| dependency["kind"].is_null() && dependency["optional"] != true)
                .filter_map(|dependency| dependency["name"].as_str())
                .collect();
            Some((package["name"].as_str()?, uses))
        })
        .collect();
    let mut found = Vec::new();
    for (from, to, _) in APART {
        let mut paths = vec![vec![from]];
        let mut seen = std::collections::HashSet::from([from]);
        while let Some(path) = paths.pop() {
            let Some(last) = path.last() else { continue };
            if *last == to {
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
fn the_engines_never_build_the_lichess_client() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = apart_crates_building_each_other(&metadata);
    assert!(
        found.is_empty(),
        "a core crate builds one it is kept apart from ({APART:?}); hand it what it needs \
         through `kchess-core` instead: {found:?}"
    );
}

#[test]
fn a_crate_building_one_kept_apart_is_found_with_its_path() {
    let package = |name: &str, dependencies: serde_json::Value| serde_json::json!({ "name": name, "dependencies": dependencies });
    let normal = |name: &str| serde_json::json!({ "name": name, "kind": null, "optional": false });
    let metadata = serde_json::json!({ "packages": [
        package("kchess-core-engine", serde_json::json!([
            normal("kchess-core-base"),
            // A test's: never in the engines' own build.
            { "name": "kchess-core-lichess", "kind": "dev", "optional": false },
        ])),
        package("kchess-core-base", serde_json::json!([])),
        package("kchess-core-lichess", serde_json::json!([normal("kchess-core-base")])),
    ]});
    assert!(apart_crates_building_each_other(&metadata).is_empty());

    let metadata = serde_json::json!({ "packages": [
        package("kchess-core-engine", serde_json::json!([normal("kchess-core-gamedb")])),
        package("kchess-core-gamedb", serde_json::json!([normal("kchess-core-lichess")])),
        package("kchess-core-lichess", serde_json::json!([])),
    ]});
    assert_eq!(
        apart_crates_building_each_other(&metadata),
        ["kchess-core-engine → kchess-core-gamedb → kchess-core-lichess"]
    );
}
