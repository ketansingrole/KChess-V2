const APART: [(&str, &str, &str); 1] = [(
    "kchess-core-engine",
    "kchess-core-lichess",
    "the engines reach Lichess's engine host through `kchess_core_base::external_engine` and \
     its reviews through `engine::bridge::FetchLichess` (2026-12-04: the engines named Lichess, \
     so they waited for it to build and rebuilt after every edit to it)",
)];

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
