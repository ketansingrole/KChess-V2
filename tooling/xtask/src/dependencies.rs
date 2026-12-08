//! Every dependency a member's manifest lists is named in its Rust: a crate left behind when the
//! code using it moved still compiled and linked into every build (the app kept `resvg`, `image`
//! and `getrandom` after the code drawing a game's picture and drawing a Chess960 start had moved
//! to `kchess-ui-board` and `kchess-games`; the command line kept `kchess-core`). `cargo machete`
//! finds the same from the same reading: a crate is used when its name is a path's first segment
//! (`serde::`, `use serde`) somewhere in the member's sources.

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::util::root;

    /// A dependency named nowhere in its member's Rust that it still needs, and why.
    /// A helper the core crates' tests share is a dependency of theirs (`kchess-core-testkit`),
    /// never a file one crate's tests include from another's folder by `#[path]`: those named
    /// their dependencies only in the other crate's Rust, so each needed an entry here
    /// (`kchess-testkit` for the loopback fixture, `kchess-host` for the wire recordings' check).
    const KEPT: [(&str, &str, &str); 3] = [
        (
            "apps/gpui",
            "gpui-pre-apple",
            "its library is named `gpui_apple` (the screenshots' text system, `src/e2e/screens.rs`)",
        ),
        (
            "apps/gpui",
            "gpui-pre-wgpu",
            "its library is named `gpui_wgpu` (the Linux screenshots' renderer, `src/e2e/screens.rs`)",
        ),
        (
            "apps/gpui",
            "gpui-pre-windows",
            "its library is named `gpui_windows` (the Windows screenshots' renderer, \
             `src/e2e/screens.rs`)",
        ),
    ];

    /// The `[workspace] members` of the root manifest.
    fn members(manifest: &str) -> Vec<String> {
        manifest
            .lines()
            .find(|line| line.starts_with("members = ["))
            .map(|line| {
                line.split('"')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The dependencies a manifest lists, in any dependencies section (a target's too).
    fn dependencies(manifest: &str) -> Vec<String> {
        let mut listed = Vec::new();
        let mut in_section = false;
        for line in manifest.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_section = line.ends_with("dependencies]");
                continue;
            }
            if !in_section || line.starts_with('#') || line.is_empty() {
                continue;
            }
            let Some((key, _)) = line.split_once('=') else {
                continue;
            };
            let name = key.trim().trim_end_matches(".workspace").trim();
            if !name.is_empty() {
                listed.push(name.to_string());
            }
        }
        listed
    }

    /// Whether `text` names the crate `ident` as a path's first segment.
    fn names(text: &str, ident: &str) -> bool {
        let bytes = text.as_bytes();
        let mut from = 0;
        while let Some(found) = text[from..].find(ident) {
            let start = from + found;
            let end = start + ident.len();
            from = end;
            let before = start.checked_sub(1).map(|at| bytes[at]);
            if before
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b':')
            {
                continue;
            }
            let after = &text[end..];
            if after.starts_with("::") {
                return true;
            }
            let lead = text[..start].trim_end();
            if (lead.ends_with("use") || lead.ends_with("extern crate"))
                && after.starts_with([';', ' ', ':'])
            {
                return true;
            }
        }
        false
    }

    fn sources(dir: &Path, into: &mut String) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    sources(&path, into);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                into.push_str(&text);
                into.push('\n');
            }
        }
    }

    /// A member's lines that name a workspace crate by its path rather than through
    /// `[workspace.dependencies]`; `kchess-hack` stays per package, as `cargo hakari` writes it.
    fn by_path(manifest: &str) -> Vec<String> {
        manifest
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("kchess-") && !line.starts_with("kchess-hack"))
            .filter(|line| line.contains("path"))
            .map(str::to_string)
            .collect()
    }

    /// A member names another workspace crate as `kchess-core.workspace = true`, so a moved crate
    /// changes one line of the root manifest.
    #[test]
    fn members_name_workspace_crates_through_the_workspace() {
        let root = root();
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("the root manifest");
        let mut found = Vec::new();
        for member in members(&manifest) {
            let text = std::fs::read_to_string(root.join(&member).join("Cargo.toml"))
                .expect("a member's manifest");
            for line in by_path(&text) {
                found.push(format!(
                    "{member}/Cargo.toml: `{line}`: write `<crate>.workspace = true` and add its \
                     path to the root Cargo.toml's [workspace.dependencies]"
                ));
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn a_workspace_crate_named_by_path_is_found() {
        let manifest = "[dependencies]\nkchess-core.workspace = true\nkchess-hack = { version = \"0.1\", path = \"../kchess-hack\" }\nkchess-domain = { path = \"../kchess-domain\" }\n";
        assert_eq!(
            by_path(manifest),
            ["kchess-domain = { path = \"../kchess-domain\" }"]
        );
    }

    #[test]
    fn every_dependency_is_named_in_its_members_rust() {
        let root = root();
        let workspace =
            std::fs::read_to_string(root.join("Cargo.toml")).expect("the root manifest");
        let mut unused = Vec::new();
        for member in members(&workspace) {
            let dir = root.join(&member);
            let manifest =
                std::fs::read_to_string(dir.join("Cargo.toml")).expect("a member's manifest");
            // The workspace hack names its dependencies only to fix their features.
            if member == "crates/kchess-hack" {
                continue;
            }
            let mut text = String::new();
            sources(&dir, &mut text);
            for dependency in dependencies(&manifest) {
                let ident = dependency.replace('-', "_");
                let kept = KEPT
                    .iter()
                    .any(|(kept_in, name, _)| *kept_in == member && *name == dependency);
                if dependency != "kchess-hack" && !kept && !names(&text, &ident) {
                    unused.push(format!("{member}: {dependency}"));
                }
            }
        }
        assert!(
            unused.is_empty(),
            "dependencies named nowhere in their member's Rust (remove them, or keep one in \
             `KEPT` with why): {unused:?}"
        );
    }

    #[test]
    fn a_crate_is_named_by_a_paths_first_segment() {
        assert!(names("use serde::Serialize;", "serde"));
        assert!(names("let x = serde_json::json!({});", "serde_json"));
        assert!(names("use futures;", "futures"));
        assert!(!names("use serde_json::Value;", "serde"));
        assert!(!names("kchess_ui_board::image::draw()", "image"));
        assert!(!names("// an image of the board", "image"));
        assert_eq!(
            dependencies(
                "[dependencies]\nserde.workspace = true\n# a note\nimage = { version = \"0.25\" }\n\n[target.'cfg(windows)'.dependencies]\nwindows = \"0.61\"\n[lints]\nworkspace = true\n"
            ),
            ["serde", "image", "windows"]
        );
    }

    /// Each `#[path = "…"]` in `text` (a file in `dir`) that leaves `member`'s folder, as the path
    /// it names. Lexical: `..` steps out of the folder the file is in.
    fn outside_paths(member: &Path, dir: &Path, text: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in text.lines() {
            let Some(rest) = line.trim().strip_prefix("#[path = \"") else {
                continue;
            };
            let Some((named, _)) = rest.split_once('"') else {
                continue;
            };
            let mut at = dir.to_path_buf();
            for part in named.split('/') {
                match part {
                    ".." => {
                        at.pop();
                    }
                    "." | "" => {}
                    part => at.push(part),
                }
            }
            if !at.starts_with(member) {
                found.push(named.to_string());
            }
        }
        found
    }

    fn includes_outside(member: &Path, dir: &Path, into: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    includes_outside(member, &path, into);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                for named in outside_paths(member, dir, &text) {
                    into.push(format!("{}: {named}", path.display()));
                }
            }
        }
    }

    /// No member's integration tests include a file from another member's folder by `#[path]`:
    /// the core crates' tests shared some ten helpers so (`kchess-core/tests/support/mod.rs` →
    /// the engines' → the Lichess service's `waits.rs`), each crate's dependencies named only in
    /// another's Rust, until they moved into `kchess-core-testkit`. A helper tests share goes
    /// there. (xtask compiles two of the core's data files by `#[path]`, `pinned.rs` and
    /// `source_check.rs`, to check the very values the core ships without depending on it.)
    #[test]
    fn no_members_tests_include_another_members_files() {
        let root = root();
        let workspace =
            std::fs::read_to_string(root.join("Cargo.toml")).expect("the root manifest");
        let mut found = Vec::new();
        for member in members(&workspace) {
            let dir = root.join(&member);
            includes_outside(&dir, &dir.join("tests"), &mut found);
        }
        assert!(
            found.is_empty(),
            "a member's tests include another's file by `#[path]`; share it through a crate \
             (`kchess-core-testkit` for the core's tests): {found:?}"
        );
    }

    #[test]
    fn an_include_leaving_its_member_is_found() {
        let member = Path::new("/r/crates/a");
        let dir = Path::new("/r/crates/a/tests/a");
        let text = "#[path = \"../support/mod.rs\"]\nmod support;\n\
                    #[path = \"../../../b/tests/support/wire.rs\"]\nmod wire;\n";
        assert_eq!(
            outside_paths(member, dir, text),
            ["../../../b/tests/support/wire.rs"]
        );
    }

    /// The members only tests link (`members::Role::TestSupport`, `kchess-core-testkit`) are only
    /// ever a dev-dependency, so nothing shipped builds them, and a program cannot come to rely
    /// on a test's helper.
    fn test_support_built(metadata: &serde_json::Value) -> Vec<String> {
        let mut found = Vec::new();
        for package in metadata["packages"].as_array().into_iter().flatten() {
            let name = package["name"].as_str().unwrap_or_default();
            for listed in package["dependencies"].as_array().into_iter().flatten() {
                let dependency = listed["name"].as_str().unwrap_or_default();
                if listed["kind"] != "dev"
                    && crate::members::test_support().any(|helper| helper == dependency)
                {
                    found.push(format!("{name} → {dependency}"));
                }
            }
        }
        found
    }

    #[test]
    fn the_tests_helpers_are_only_dev_dependencies() {
        let text = crate::util::output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .expect("cargo metadata");
        let metadata: serde_json::Value = serde_json::from_str(&text).expect("its JSON");
        let found = test_support_built(&metadata);
        assert!(
            found.is_empty(),
            "a test helper crate is a normal or build dependency; name it under \
             [dev-dependencies]: {found:?}"
        );
    }

    #[test]
    fn a_test_helper_built_as_a_normal_dependency_is_found() {
        let metadata = serde_json::json!({ "packages": [
            { "name": "kchess-core-store", "dependencies": [
                { "name": "kchess-core-testkit", "kind": "dev" }
            ]},
            { "name": "kchess-cli", "dependencies": [
                { "name": "kchess-core-testkit", "kind": null },
                { "name": "kchess-core", "kind": null }
            ]}
        ]});
        assert_eq!(
            test_support_built(&metadata),
            ["kchess-cli → kchess-core-testkit"]
        );
    }

    /// The features `features` turn on in a package whose feature table is `table`, its own
    /// features followed through (`real-core` turns on `test-support`).
    fn closure(table: &serde_json::Value, features: &[String]) -> Vec<String> {
        let mut on: Vec<String> = features.to_vec();
        let mut next = 0;
        while next < on.len() {
            for entry in table[&on[next]].as_array().into_iter().flatten() {
                if let Some(feature) = entry.as_str()
                    && !feature.contains(['/', ':'])
                    && !on.iter().any(|known| known == feature)
                {
                    on.push(feature.to_string());
                }
            }
            next += 1;
        }
        on
    }

    /// What a member's `test-support` feature turns on in its dependencies, its own tests turn on
    /// too. Its `cfg(any(test, feature = "test-support"))` code builds in both, and calls into
    /// what those dependencies build only under their own `test-support`: `kchess-ui-board`'s
    /// puzzle board heard a phrase through `kchess-ui-audio`'s, which its tests never turned on.
    /// A workspace run unifies the features, so only `cargo test -p kchess-ui-board` failed to
    /// compile.
    #[test]
    fn a_members_tests_turn_on_what_its_test_support_does() {
        let text = crate::util::output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .expect("cargo metadata");
        let metadata: serde_json::Value = serde_json::from_str(&text).expect("its JSON");
        let packages = metadata["packages"].as_array().expect("its packages");
        let table = |name: &str| {
            packages
                .iter()
                .find(|package| package["name"] == name)
                .map(|package| package["features"].clone())
        };
        let mut missing = Vec::new();
        for package in packages {
            let name = package["name"].as_str().expect("a name");
            let wanted = package["features"]["test-support"]
                .as_array()
                .into_iter()
                .flatten();
            for entry in wanted.filter_map(|entry| entry.as_str()) {
                let Some((dependency, feature)) = entry.split_once('/') else {
                    continue;
                };
                let dependency = dependency.trim_end_matches('?');
                let Some(features) = table(dependency) else {
                    continue;
                };
                let mut asked = Vec::new();
                for listed in package["dependencies"].as_array().into_iter().flatten() {
                    let named = listed["rename"].as_str().or(listed["name"].as_str());
                    let built = listed["kind"].is_null() || listed["kind"] == "dev";
                    if named == Some(dependency) && built {
                        if listed["uses_default_features"] == true {
                            asked.push("default".to_string());
                        }
                        asked.extend(
                            listed["features"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|feature| feature.as_str())
                                .map(str::to_string),
                        );
                    }
                }
                if !closure(&features, &asked).iter().any(|on| on == feature) {
                    missing.push(format!("{name}: {dependency}/{feature}"));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "a member's tests build its test-support code without what that code calls: turn \
             these on in its [dev-dependencies]: {missing:?}"
        );
    }
}
