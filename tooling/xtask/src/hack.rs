//! The workspace hack (`crates/kchess-hack`, `.config/hakari.toml`): every package depends on it,
//! so every build resolves the shared dependencies with one feature set.
//!
//! Without it Cargo unified features over the packages a command selected: `cargo test -p
//! kchess-core` built tokio without `signal`, `-p kchess-service` with it, and getrandom, serde and
//! 30 more differed against the whole workspace. Each feature set gave tokio and every crate above
//! it a new hash, so switching selection compiled the core and its tests again and `target/` kept
//! every copy (2026-11-10, one check-fast then `cargo test -p kchess-core`: 19 more units and
//! incremental caches, 2.0 GB, 65 s).

use std::collections::{BTreeMap, BTreeSet};

use crate::util::{Result, available, output, root, run, say};

const MANIFEST: &str = "crates/kchess-hack/Cargo.toml";
const CONFIG: &str = ".config/hakari.toml";
const DEPENDABOT: &str = ".github/dependabot.yml";
/// The fuzz targets' own workspace (`fuzz/`): it depends on `kchess-domain` and `kchess-readers`,
/// and so on the hack, but Dependabot updates only the root's lock, so its lock missed each
/// package the hack gained (byteorder on 2026-11-18, socket2 on 11-20) and `check` refused it.
pub const FUZZ: &str = "fuzz/Cargo.toml";

/// Whether `check` reads `file`: the hack's settings, Dependabot's hold list, and the manifests
/// and lock it is written from.
pub fn reads(file: &str) -> bool {
    file == CONFIG || file == DEPENDABOT || crate::members::is_manifest(file)
}

/// How `.github/dependabot.yml` holds a package only the hack depends on to the hack's
/// requirement. Dependabot raises a requirement in whichever manifest names it, and hakari writes
/// the hack's from what the real crates resolve: it once raised the hack's zbus 5 to 6, which
/// nothing used, so the lockfile gained a second zbus and the hack no longer matched (2026-11-10).
/// Patch and security updates still come; a 0.x package's minor is its major.
const KEPT: &str = "update-types: [version-update:semver-major, version-update:semver-minor]";

/// The platforms the hack is written for: `platforms` in `.config/hakari.toml`.
fn platforms(config: &str) -> Vec<String> {
    config
        .lines()
        .skip_while(|line| !line.starts_with("platforms = ["))
        .skip(1)
        .take_while(|line| !line.starts_with(']'))
        .filter_map(|line| {
            line.trim()
                .trim_end_matches(',')
                .strip_prefix('"')?
                .strip_suffix('"')
        })
        .map(str::to_string)
        .collect()
}

/// The hack as `cargo hakari` writes it, and every package depending on it, when cargo-hakari is
/// installed (CI installs it); and the hack's dependencies all headless ones. Not `cargo hakari
/// verify`: it also wants one feature set for the app's own dependencies, which stay out.
pub fn check() -> Result {
    if available("cargo", &["hakari", "--version"]) {
        run("cargo", &["hakari", "generate", "--diff"])
            .and_then(|()| run("cargo", &["hakari", "manage-deps", "--dry-run"]))
            .map_err(|cause| {
                format!("{cause}\nThe hack is out of date: run `cargo xtask hack`.")
            })?;
    } else {
        say("cargo-hakari is not installed (`cargo install cargo-hakari`): CI checks the hack.");
    }
    let text = read(MANIFEST)?;
    let platforms = platforms(&read(CONFIG)?);
    if platforms.is_empty() {
        return Err(format!("{CONFIG} names no platforms."));
    }
    let members = crate::check::members()?;
    every_headless_package_ships(&members, &platforms)?;
    headless_packages_build_nothing_more(&text, &members, &platforms)?;
    for platform in &platforms {
        one_feature_set(platform)?;
    }
    let metadata = metadata()?;
    let source = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    if let unnamed @ [_, ..] = unnamed(&metadata, source).as_slice() {
        return Err(format!("{} {NAMED_HELP}", unnamed.join(", ")));
    }
    unkept(&hack_only(&metadata), &kept(&read(DEPENDABOT)?))
}

/// `cargo tree` of `selection` on `platform`, its normal, build and dev dependencies (`edges`
/// adds to them), each package as `format` writes it.
fn tree(selection: &[&str], platform: &str, edges: &str, format: &str) -> Result<String> {
    let mut args = vec!["tree", "--locked"];
    args.extend(selection);
    args.extend([
        "-e", edges, "--target", platform, "--prefix", "none", "-f", format,
    ]);
    output("cargo", &args)
}

/// Every package counted headless is one a shipped program depends on.
fn every_headless_package_ships(members: &[String], platforms: &[String]) -> Result {
    let mut selection = Vec::new();
    for program in crate::members::shipped()
        .filter(|member| crate::members::role(member) == crate::members::Role::Program)
    {
        selection.extend(["-p", program]);
    }
    let mut shipped = BTreeSet::new();
    for platform in platforms {
        shipped.extend(packages(&tree(
            &selection,
            platform,
            "normal,build,dev",
            "{p}",
        )?));
    }
    if let unreached @ [_, ..] = unreached(members, &shipped).as_slice() {
        return Err(format!(
            "{} {} counted headless, but no program depends on {}: name {} role in `ROLES` \
             (tooling/xtask/src/members.rs), or the hack makes every headless package build {} \
             dependencies.",
            unreached.join(", "),
            if unreached.len() == 1 { "is" } else { "are" },
            if unreached.len() == 1 { "it" } else { "them" },
            if unreached.len() == 1 { "its" } else { "their" },
            if unreached.len() == 1 { "its" } else { "their" },
        ));
    }
    Ok(())
}

/// The hack's dependencies are all ones the headless packages build anyway.
fn headless_packages_build_nothing_more(
    text: &str,
    members: &[String],
    platforms: &[String],
) -> Result {
    let mut selection = vec!["--prune", "kchess-hack"];
    for package in members
        .iter()
        .filter(|member| crate::members::headless(member))
    {
        selection.extend(["-p", package.as_str()]);
    }
    let mut headless = BTreeSet::new();
    for platform in platforms {
        headless.extend(packages(&tree(
            &selection,
            platform,
            "normal,build,dev",
            "{p}",
        )?));
    }
    if let extra @ [_, ..] = outside(&dependencies(text), &headless).as_slice() {
        return Err(format!(
            "The hack makes the headless packages build {}: add {} to `[final-excludes]` in \
             .config/hakari.toml and run `cargo hakari generate`.",
            extra.join(", "),
            if extra.len() == 1 { "it" } else { "them" }
        ));
    }
    Ok(())
}

/// On `platform` the app builds each dependency with the features the rest of the workspace does.
fn one_feature_set(platform: &str) -> Result {
    let features = |selection: &[&str]| -> Result<BTreeMap<String, BTreeSet<String>>> {
        let edges = "normal,build,dev,no-proc-macro";
        Ok(feature_sets(&tree(
            selection,
            platform,
            edges,
            "{p} [{f}]",
        )?))
    };
    let app = features(&["-p", crate::members::APP])?;
    let rest = features(&["--workspace", "--exclude", crate::members::APP])?;
    if let differing @ [_, ..] = differing(&app, &rest).as_slice() {
        return Err(format!(
            "On {platform} the app builds {} with other features than the rest of the \
             workspace, so each build rebuilds it and every crate above it, GPUI's too: \
             enable only what the workspace's other packages do (see \
             `hack::one_feature_set_for_the_app_and_the_rest`).",
            differing.join("; ")
        ));
    }
    Ok(())
}

/// `hack`: writes everything `check` wants to follow the dependencies, so a crate update needs no
/// hand afterwards (`.github/workflows/dependabot-hack.yml` runs it on Dependabot's pull
/// requests): the hack and the lock (`cargo hakari generate`), each package's dependency on it
/// (`cargo hakari manage-deps`), Dependabot's hold list, and the fuzz targets' lock. Then checks
/// it all, since a dependency the headless packages lack needs a person's `[final-excludes]`.
pub fn write() -> Result {
    if !available("cargo", &["hakari", "--version"]) {
        return Err("`cargo xtask hack` needs cargo-hakari: `cargo install cargo-hakari`.".into());
    }
    run("cargo", &["hakari", "generate"])?;
    run("cargo", &["hakari", "manage-deps", "--yes"])?;
    let config = read(DEPENDABOT)?;
    let held = hold(&config, &hack_only(&metadata()?))?;
    if held != config {
        std::fs::write(root().join(DEPENDABOT), held)
            .map_err(|cause| format!("{DEPENDABOT}: {cause}"))?;
        say(&format!(
            "{DEPENDABOT} holds the packages only the hack depends on."
        ));
    }
    // Only what the manifests changed: the packages it already locks keep their versions.
    run("cargo", &["update", "--workspace", "--manifest-path", FUZZ])?;
    check()
}

fn read(path: &str) -> Result<String> {
    std::fs::read_to_string(root().join(path)).map_err(|cause| format!("{path}: {cause}"))
}

fn metadata() -> Result<serde_json::Value> {
    let metadata = output(
        "cargo",
        &["metadata", "--format-version", "1", "--no-deps", "--locked"],
    )?;
    serde_json::from_str(&metadata).map_err(|cause| format!("cargo metadata: {cause}"))
}

/// How a package's code names the hack. Its code uses nothing of the hack, so without this line
/// Cargo's `unused_dependencies` lint (Rust 1.100) warns about the dependency every time it
/// compiles the package.
const NAMED: &str = "use kchess_hack as _;";
const NAMED_HELP: &str = "depend on the hack (`cargo xtask hack`) without naming it: add \
                          `use kchess_hack as _;` to the root of its library or program.";

/// The packages that depend on the hack but name it in none of their libraries' or programs'
/// roots (`src_path` in `cargo metadata --no-deps`), read by `read`.
fn unnamed(metadata: &serde_json::Value, read: impl Fn(&str) -> String) -> Vec<String> {
    let packages = metadata["packages"].as_array().into_iter().flatten();
    packages
        .filter(|package| {
            let mut dependencies = package["dependencies"].as_array().into_iter().flatten();
            dependencies.any(|dependency| dependency["name"] == "kchess-hack")
        })
        .filter(|package| {
            let targets = package["targets"].as_array().into_iter().flatten();
            !targets
                .filter(|target| {
                    let mut kinds = target["kind"].as_array().into_iter().flatten();
                    kinds.any(|kind| kind == "lib" || kind == "bin")
                })
                .filter_map(|target| target["src_path"].as_str())
                .any(|root| read(root).lines().any(|line| line.trim() == NAMED))
        })
        .filter_map(|package| package["name"].as_str().map(str::to_string))
        .collect()
}

/// The packages only the hack depends on, from `cargo metadata --no-deps`: no other manifest
/// names them, so Dependabot would raise the hack's requirement alone.
fn hack_only(metadata: &serde_json::Value) -> BTreeSet<String> {
    let (mut hack, mut real) = (BTreeSet::new(), BTreeSet::new());
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let names = if package["name"] == "kchess-hack" {
            &mut hack
        } else {
            &mut real
        };
        let dependencies = package["dependencies"].as_array().into_iter().flatten();
        names.extend(dependencies.filter_map(|dependency| dependency["name"].as_str()));
    }
    hack.difference(&real)
        .map(|name| name.to_string())
        .collect()
}

/// The packages `.github/dependabot.yml` holds to the hack's requirement, one line each.
fn kept(config: &str) -> BTreeSet<String> {
    let suffix = format!(", {KEPT} }}");
    config
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("- { dependency-name: ")?
                .strip_suffix(&suffix)
        })
        .map(str::to_string)
        .collect()
}

/// Whether Dependabot holds exactly the hack-only packages: a missing one can get the zbus raise,
/// a stale one no longer gets its updates in the manifest that names it now.
fn unkept(hack_only: &BTreeSet<String>, kept: &BTreeSet<String>) -> Result {
    let missing: Vec<_> = hack_only.difference(kept).collect();
    let stale: Vec<_> = kept.difference(hack_only).collect();
    if missing.is_empty() && stale.is_empty() {
        return Ok(());
    }
    let mut message = format!("{DEPENDABOT} must hold the packages only the hack depends on:");
    for name in missing {
        message.push_str(&format!(
            "\n  add `- {{ dependency-name: {name}, {KEPT} }}`"
        ));
    }
    for name in stale {
        message.push_str(&format!(
            "\n  remove {name}, which another package now depends on"
        ));
    }
    Err(message)
}

/// `config` holding exactly `names`: its hold lines replaced by one per name, in order, where
/// the first of them was.
fn hold(config: &str, names: &BTreeSet<String>) -> Result<String> {
    let mut lines = Vec::new();
    let mut first = None;
    for line in config.lines() {
        let trimmed = line.trim_start();
        if kept(line).is_empty() {
            lines.push(line.to_string());
        } else if first.is_none() {
            first = Some((lines.len(), &line[..line.len() - trimmed.len()]));
        }
    }
    let Some((at, indent)) = first else {
        return Err(format!(
            "{DEPENDABOT} has no `- {{ dependency-name: <name>, {KEPT} }}` line to write the \
             hack's packages beside."
        ));
    };
    lines.splice(
        at..at,
        names
            .iter()
            .map(|name| format!("{indent}- {{ dependency-name: {name}, {KEPT} }}")),
    );
    let mut text = lines.join("\n");
    if config.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn packages(tree: &str) -> BTreeSet<String> {
    tree.lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

/// The packages the hack's manifest depends on, in its hakari section: each entry's key, or the
/// `package` it renames (`syn-7b89eefb6aaa9bf3 = { package = "syn", … }`).
fn dependencies(manifest: &str) -> BTreeSet<String> {
    manifest
        .lines()
        .skip_while(|line| !line.starts_with("### BEGIN HAKARI SECTION"))
        .take_while(|line| !line.starts_with("### END HAKARI SECTION"))
        .filter_map(|line| {
            let (key, value) = line.split_once(" = ")?;
            let renamed = value
                .split_once("package = \"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(name, _)| name);
            Some(renamed.unwrap_or(key.trim()).to_string())
        })
        .collect()
}

fn outside(hack: &BTreeSet<String>, headless: &BTreeSet<String>) -> Vec<String> {
    hack.difference(headless).cloned().collect()
}

/// The members counted headless (`members::headless`) that no shipped program depends on: a crate
/// only the app uses, which the role table does not name, so it defaults to a library.
fn unreached(members: &[String], shipped: &BTreeSet<String>) -> Vec<String> {
    members
        .iter()
        .filter(|member| crate::members::headless(member) && !shipped.contains(*member))
        .cloned()
        .collect()
}

/// Each package of a `cargo tree -f '{p} [{f}]'` with the features it is built with.
fn feature_sets(tree: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut sets = BTreeMap::<String, BTreeSet<String>>::new();
    for line in tree.lines() {
        let Some((package, rest)) = line.split_once(" [") else {
            continue;
        };
        let Some((features, _)) = rest.split_once(']') else {
            continue;
        };
        // `name vX.Y.Z (path)`: the name and version are the package.
        let package = package.split(" (").next().unwrap_or(package).trim();
        sets.entry(package.to_string()).or_default().extend(
            features
                .split(',')
                .filter(|feature| !feature.is_empty())
                .map(str::to_string),
        );
    }
    sets
}

/// The packages from outside the workspace that both builds compile, each with the features only
/// one of them gives it. The hack leaves the app's dependencies out, so nothing else holds their
/// features alike.
fn differing(
    app: &BTreeMap<String, BTreeSet<String>>,
    rest: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let workspace = |package: &str| package.starts_with("kchess-") || package.starts_with("xtask ");
    app.iter()
        .filter(|(package, _)| !workspace(package))
        .filter_map(|(package, features)| {
            let other = rest.get(package)?;
            (features != other).then(|| {
                let only = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
                    a.difference(b).cloned().collect::<Vec<_>>().join(", ")
                };
                format!(
                    "{package} (the app only: [{}]; the rest only: [{}])",
                    only(features, other),
                    only(other, features)
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-21: the app enabled `Win32_Storage_EnhancedStorage` of the `windows` crate for one
    /// constant, which GPUI's Windows crate did not. So the rest of the workspace built `windows`
    /// without it, and with it every GPUI crate above `windows` again: CI's Windows headless job,
    /// restoring the app job's build, recompiled GPUI's chain in most of the 8 minutes its test
    /// build took. `check` compares the two builds' features on every platform.
    #[test]
    fn one_feature_set_for_the_app_and_the_rest() {
        let app = feature_sets(
            "windows v0.62.2 [Win32_Foundation,Win32_Storage_EnhancedStorage]\n\
             kchess-ui v2026.11.7 (/repo/crates/kchess-ui) [test-support]\n\
             tokio v1.54.1 [rt]\n",
        );
        let rest = feature_sets(
            "windows v0.62.2 [Win32_Foundation]\n\
             kchess-ui v2026.11.7 (/repo/crates/kchess-ui) []\n\
             tokio v1.54.1 [rt]\n\
             yaml-rust2 v0.13.0 [default]\n",
        );
        assert_eq!(
            differing(&app, &rest),
            ["windows v0.62.2 (the app only: [Win32_Storage_EnhancedStorage]; the rest only: [])"]
        );
        assert!(differing(&rest, &rest).is_empty());
    }
}
