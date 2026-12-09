//! Deletes what a build folder keeps of compiled units that no current build uses: those a newer
//! build replaced, and those left behind by a change nothing will replace them after.
//!
//! Cargo names every unit it compiles by its package and a hash. The hash covers the package's
//! version, its features, its dependencies' hashes, the profile and the compiler, and Cargo never
//! deletes one: the unit's folder (`build/<package>/<hash>`, its fingerprint and outputs, since
//! Cargo 1.100; before, `.fingerprint/<package>-<hash>`, `deps/…-<hash>…` and
//! `build/<package>-<hash>`, which 1.100 leaves where they are) and rustc's incremental cache for
//! it (`incremental/<crate>-<id>`, up to 1 GB each) stay after a release bump, a lockfile change
//! or a new compiler has given the unit a new hash. By 2026-11-10 the main checkout's `target/debug` held 104 incremental caches
//! of `kchess_service` and 74 of `kchess_core`: 76 GB of incremental caches, 31 GB of `deps`.
//!
//! Age alone says nothing about whether a unit is needed again: Cargo stamps a unit when it
//! compiles it, not when a build finds it fresh and uses it. So a unit is current when Cargo's
//! own records say a build may still use it:
//!
//! - It is the newest build of what it is (its package, target, check or build, own features and
//!   flags) among the units built on their own (nothing depends on them, or they were built
//!   after everything that does). Its older builds are replaced.
//! - Unless its package no longer has its target (a test, binary, example or bench deleted or
//!   renamed: `cargo metadata` of the workspace does not list it), or the same target was built
//!   with other features or flags more than [`LEFT_BEHIND`] after it, and this variant not since.
//!   Nothing will ever build either again under the same identity, so nothing would replace them:
//!   on 2026-11-11 the main checkout kept 86 builds of deleted tests that way.
//! - Or a current unit depends on it, by the fingerprint each fingerprint records for its
//!   dependencies. A dependency rebuilt in place since has a new fingerprint, so that one names
//!   no unit; it keeps the units it may be that were built since the dependent was. Keeping
//!   every unit of its name instead kept all 51 builds of `kchess_core` there.
//!
//! Every other unit goes: its fingerprint, outputs and incremental cache. An incremental cache
//! belongs to the unit whose compilation started it: Cargo stamps a unit's fingerprint folder
//! (`invoked.timestamp`) just before it starts rustc, which names the cache's session after its
//! own start time. A cache is deleted only when every unit of its crate started within a minute
//! before it is not current; one it cannot place is kept.
//!
//! What this gets wrong costs a build, never a wrong one: a variant built less often than every
//! [`LEFT_BEHIND`] while another is built, or a target that exists only on another branch, is
//! compiled again from scratch when next used.
//!
//! It runs with the object sweep (`sweep.rs`) under Cargo's build lock, before `check`,
//! `check-fast` and `app`. On 2026-11-10 `cargo xtask sweep --dry-run` found 922 replaced builds,
//! 63.6 GB, in the main checkout's 105 GB `target/`; on a copy of a smaller one, deleting them
//! kept `cargo build -p kchess-gpui` and `cargo test --workspace` fresh (nothing compiled).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long before an incremental session's start the unit that started it was stamped, at most.
const STARTUP: Duration = Duration::from_secs(60);
/// How far a session's start may precede its unit's stamp: the two clocks are read separately.
const SKEW: Duration = Duration::from_secs(1);
/// How much later another variant of a target (other features or flags) must have been built for
/// one not built since to be left behind: a week of building the other, so a variant used once a
/// week is kept.
pub const LEFT_BEHIND: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Each workspace package's target names, as `cargo metadata` lists them.
pub type Targets = HashMap<String, HashSet<String>>;

/// One compiled unit, from its fingerprint.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// The fingerprint folder's name, `<package>-<hash>`.
    pub folder: String,
    /// Its package's name.
    pub package: String,
    /// Whether it is the run of a build script, which its package's library depends on.
    pub build_run: bool,
    /// What it is: two units with the same identity are builds of one thing.
    pub identity: String,
    /// What it builds, however: the identity without its features and flags.
    pub target: String,
    /// Its fingerprint file's stem (`lib-kchess_core`, `test-integration-test-core_close`).
    pub stem: String,
    /// The crate rustc compiles for it, which names its incremental cache.
    pub krate: String,
    /// Its own fingerprint, as its dependents record it.
    pub fingerprint: Option<u64>,
    /// Its dependencies: the crate name it uses each by, and their fingerprints.
    pub dependencies: Vec<(String, u64)>,
    /// When Cargo last started compiling it.
    pub invoked: Option<SystemTime>,
}

/// What a sweep of one profile folder deletes, and how big it is.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub paths: Vec<PathBuf>,
    pub units: usize,
    pub bytes: u64,
}

/// The unit hash in a `deps` file's name (`lib<crate>-<hash>.rlib`, `<crate>-<hash>`,
/// `<crate>-<hash>.<cgu>.rcgu.o`), when it has one.
pub fn hash_of(file: &str) -> Option<&str> {
    let stem = file.split('.').next()?;
    let hash = stem.rsplit_once('-')?.1;
    (hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

/// Whether a unit was checked (`cargo check`, clippy: metadata only) or built, from its outputs'
/// file names; neither when it has none in `deps` (a build script's run, or outputs gone).
pub fn mode(outputs: &[&str]) -> &'static str {
    if outputs
        .iter()
        .any(|name| !name.ends_with(".d") && !name.ends_with(".rmeta") && !name.ends_with(".o"))
    {
        "build"
    } else if outputs.iter().any(|name| name.ends_with(".rmeta")) {
        "check"
    } else {
        "other"
    }
}

/// The crate rustc compiles for a fingerprint file's stem (`lib-kchess_core`,
/// `test-integration-test-core_close`, `bin-kchess-fake-uci`, `build-script-build-script-build`).
pub fn crate_of(stem: &str) -> String {
    let stem = stem.strip_prefix("test-").unwrap_or(stem);
    let name = [
        "integration-test-",
        "build-script-",
        "example-",
        "bench-",
        "lib-",
        "bin-",
    ]
    .iter()
    .find_map(|kind| stem.strip_prefix(kind))
    .unwrap_or(stem);
    name.replace('-', "_")
}

/// The unit a fingerprint file describes: `json` is its `<stem>.json`, `own` the hexadecimal
/// fingerprint in the file `<stem>`. `None` when it cannot be read, so the unit is never deleted.
pub fn unit(
    folder: &str,
    stem: &str,
    json: &str,
    own: Option<&str>,
    mode: &str,
    invoked: Option<SystemTime>,
) -> Option<Unit> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let package = folder.rsplit_once('-')?.0;
    let field = |name: &str| value.get(name).map(ToString::to_string).unwrap_or_default();
    let dependencies = value
        .get("deps")?
        .as_array()?
        .iter()
        .filter_map(|dependency| {
            Some((
                dependency.get(1)?.as_str()?.to_string(),
                dependency.get(3)?.as_u64()?,
            ))
        })
        .collect();
    let compile_kind = field("compile_kind");
    Some(Unit {
        folder: folder.to_string(),
        package: package.to_string(),
        build_run: stem.starts_with("run-build-script-"),
        identity: [
            package,
            stem,
            mode,
            &field("features"),
            &field("rustflags"),
            &field("config"),
            &compile_kind,
        ]
        .join(" "),
        target: [package, stem, mode, &compile_kind].join(" "),
        stem: stem.to_string(),
        krate: crate_of(stem),
        fingerprint: own.and_then(fingerprint),
        dependencies,
        invoked,
    })
}

/// A fingerprint as Cargo writes it to a file: its eight bytes, little-endian, in hexadecimal.
pub fn fingerprint(hex: &str) -> Option<u64> {
    let hex = hex.trim();
    if hex.len() != 16 || !hex.is_ascii() {
        return None;
    }
    let mut bytes = [0; 8];
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).ok()?;
    }
    Some(u64::from_le_bytes(bytes))
}

/// The units still in use: the newest of each identity among the units built on their own
/// (nothing depends on them, or they were built after everything that does), unless `removed`
/// says their target is gone or another variant of it left them behind, and what they depend
/// on. A dependency whose fingerprint none has any more was rebuilt since, so it is one of the
/// units it may be (its package's build script runs, or each library of its name) built since
/// the dependent was, and those are kept.
pub fn current(units: &[Unit], removed: impl Fn(&Unit) -> bool) -> HashSet<usize> {
    let mut dependents: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut latest: HashMap<&str, Option<SystemTime>> = HashMap::new();
    for (index, unit) in units.iter().enumerate() {
        for (_, dependency) in &unit.dependencies {
            dependents.entry(*dependency).or_default().push(index);
        }
        let entry = latest.entry(&unit.target).or_insert(unit.invoked);
        *entry = (*entry).max(unit.invoked);
    }
    let mut on_their_own = Vec::new();
    for (index, unit) in units.iter().enumerate() {
        let users = unit
            .fingerprint
            .and_then(|own| dependents.get(&own))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let on_its_own = users.iter().all(|user| units[*user].invoked < unit.invoked);
        if on_its_own {
            on_their_own.push(index);
        }
    }
    let mut newest: HashMap<&str, Option<SystemTime>> = HashMap::new();
    for index in &on_their_own {
        let unit = &units[*index];
        let entry = newest.entry(&unit.identity).or_insert(unit.invoked);
        *entry = (*entry).max(unit.invoked);
    }
    let mut by_fingerprint: HashMap<u64, Vec<usize>> = HashMap::new();
    for (index, unit) in units.iter().enumerate() {
        if let Some(own) = unit.fingerprint {
            by_fingerprint.entry(own).or_default().push(index);
        }
    }
    let left_behind = |unit: &Unit| {
        let latest = latest.get(unit.target.as_str()).copied().flatten();
        unit.invoked.zip(latest).is_some_and(|(built, latest)| {
            latest
                .duration_since(built)
                .is_ok_and(|gap| gap > LEFT_BEHIND)
        })
    };
    let mut live: HashSet<usize> = HashSet::new();
    // Builds of one thing stamped at the same moment are all kept.
    let mut stack: Vec<usize> = on_their_own
        .into_iter()
        .filter(|index| {
            let unit = &units[*index];
            newest.get(unit.identity.as_str()) == Some(&unit.invoked)
                && !left_behind(unit)
                && !removed(unit)
        })
        .collect();
    while let Some(index) = stack.pop() {
        if !live.insert(index) {
            continue;
        }
        let unit = &units[index];
        for (name, dependency) in &unit.dependencies {
            match by_fingerprint.get(dependency) {
                Some(found) => stack.extend(found),
                None => stack.extend(units.iter().enumerate().filter_map(|(other, candidate)| {
                    let may_be = if name == "build_script_build" {
                        candidate.build_run && candidate.package == unit.package
                    } else {
                        !candidate.build_run && candidate.krate == *name
                    };
                    let since = candidate.invoked.is_none() || candidate.invoked >= unit.invoked;
                    (may_be && since).then_some(other)
                })),
            }
        }
    }
    live
}

/// The name of the target a fingerprint file's stem builds, when it is one its package may drop
/// (a test, binary, example or bench); `None` for its library and build script, which last as
/// long as the package.
pub fn droppable(stem: &str) -> Option<&str> {
    let stem = stem.strip_prefix("test-").unwrap_or(stem);
    ["integration-test-", "example-", "bench-", "bin-"]
        .iter()
        .find_map(|kind| stem.strip_prefix(kind))
}

/// Whether `unit` builds a target its workspace package no longer has. A package not in
/// `targets` (a dependency's, or one this cannot tell) keeps every target.
pub fn removed(unit: &Unit, targets: &Targets) -> bool {
    targets
        .get(&unit.package)
        .is_some_and(|names| droppable(&unit.stem).is_some_and(|name| !names.contains(name)))
}

/// Each package's target names in `cargo metadata --no-deps` output; `None` when it cannot be
/// read.
pub fn targets_of(metadata: &str) -> Option<Targets> {
    let value: serde_json::Value = serde_json::from_str(metadata).ok()?;
    value
        .get("packages")?
        .as_array()?
        .iter()
        .map(|package| {
            let names = package
                .get("targets")?
                .as_array()?
                .iter()
                .map(|target| Some(target.get("name")?.as_str()?.to_string()))
                .collect::<Option<HashSet<String>>>()?;
            Some((package.get("name")?.as_str()?.to_string(), names))
        })
        .collect()
}

/// The targets of the workspace at `workspace`, from Cargo: `None` when it has none or Cargo
/// cannot say, so no target counts as removed.
pub fn workspace_targets(workspace: &Path) -> Option<Targets> {
    let output = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .arg("--manifest-path")
        .arg(workspace.join("Cargo.toml"))
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    targets_of(&String::from_utf8_lossy(&output.stdout))
}

/// When an incremental session folder (`s-<start>-<random>[-<id>]`) started: rustc names it
/// with its start time in microseconds, in base 36.
pub fn session_start(name: &str) -> Option<SystemTime> {
    let start = name.strip_prefix("s-")?.split('-').next()?;
    let micros = u64::from_str_radix(start, 36).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_micros(micros))
}

/// Whether the incremental cache of `krate` whose newest session started at `start` belongs only
/// to superseded units: every unit of that crate stamped in the minute before is one, and there
/// is at least one.
pub fn cache_superseded(
    krate: &str,
    start: SystemTime,
    units: &[Unit],
    live: &HashSet<usize>,
) -> bool {
    let mut starters = units.iter().enumerate().filter(|(_, unit)| {
        unit.krate == krate
            && unit.invoked.is_some_and(|invoked| {
                invoked <= start + SKEW
                    && start
                        .duration_since(invoked)
                        .map_or(true, |gap| gap <= STARTUP)
            })
    });
    let first = starters.next();
    first.is_some_and(|(index, _)| !live.contains(&index))
        && starters.all(|(index, _)| !live.contains(&index))
}

/// Where one unit's files are: its fingerprint folder and the names of its outputs, which tell a
/// check from a build, under `folder` (`<package>-<hash>`); and everything that goes with it.
#[derive(Debug)]
struct Found {
    folder: String,
    fingerprint: PathBuf,
    outputs: Vec<String>,
    paths: Vec<PathBuf>,
}

/// The units of the layout Cargo used before 1.100: fingerprints in `.fingerprint/<package>-<hash>`,
/// outputs in `deps` (and `examples`) by their hash, a build script's in `build/<package>-<hash>`.
/// Cargo 1.100 leaves them where they are and builds elsewhere, so a newer build of each replaces
/// it as any other.
fn flat(profile: &Path) -> Vec<Found> {
    // Examples are built into their own folder: without their outputs, an example's check and
    // its build would look the same, and the newer would replace the other.
    let files: Vec<(PathBuf, String)> = ["deps", "examples"]
        .iter()
        .flat_map(|folder| {
            let folder = profile.join(folder);
            names(&folder)
                .into_iter()
                .map(move |name| (folder.clone(), name))
        })
        .collect();
    let mut by_hash: HashMap<&str, Vec<&(PathBuf, String)>> = HashMap::new();
    for file in &files {
        if let Some(hash) = hash_of(&file.1) {
            by_hash.entry(hash).or_default().push(file);
        }
    }
    names(&profile.join(".fingerprint"))
        .into_iter()
        .map(|folder| {
            let hash = folder.rsplit('-').next().unwrap_or_default();
            let mine = by_hash.get(hash).map(Vec::as_slice).unwrap_or_default();
            let fingerprint = profile.join(".fingerprint").join(&folder);
            let mut paths = vec![fingerprint.clone()];
            let build = profile.join("build").join(&folder);
            if build.exists() {
                paths.push(build);
            }
            paths.extend(mine.iter().map(|(at, name)| at.join(name)));
            Found {
                outputs: mine.iter().map(|(_, name)| name.clone()).collect(),
                fingerprint,
                paths,
                folder,
            }
        })
        .collect()
}

/// The units of Cargo 1.100's layout: each in a folder of its own, `build/<package>/<hash>`, with
/// its fingerprint in `fingerprint` and its outputs in `out`; a build script's run has `run`
/// beside them, and its `out` is the script's own (`OUT_DIR`), no output of Cargo's.
fn nested(profile: &Path) -> Vec<Found> {
    let build = profile.join("build");
    names(&build)
        .into_iter()
        .flat_map(|package| {
            let folder = build.join(&package);
            names(&folder).into_iter().filter_map(move |hash| {
                let unit = folder.join(&hash);
                let fingerprint = unit.join("fingerprint");
                if !fingerprint.is_dir() {
                    return None;
                }
                let outputs = if unit.join("run").is_dir() {
                    Vec::new()
                } else {
                    names(&unit.join("out"))
                };
                Some(Found {
                    folder: format!("{package}-{hash}"),
                    fingerprint,
                    outputs,
                    paths: vec![unit],
                })
            })
        })
        .collect()
}

/// Everything a profile folder (`target/debug`) keeps of units no current build uses, in either
/// of Cargo's layouts, given its workspace's `targets` (`None`: no target counts as removed).
pub fn plan(profile: &Path, targets: Option<&Targets>) -> Plan {
    let found: Vec<Found> = flat(profile).into_iter().chain(nested(profile)).collect();
    let mut units = Vec::new();
    // The units each place holds, by their index in `units`.
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); found.len()];
    let mut unreadable = HashSet::new();
    for (index, place) in found.iter().enumerate() {
        let invoked = crate::util::modified(&place.fingerprint.join("invoked.timestamp"));
        let outputs: Vec<&str> = place.outputs.iter().map(String::as_str).collect();
        let mode = mode(&outputs);
        let stems = names(&place.fingerprint);
        for json in stems.iter().filter(|name| name.ends_with(".json")) {
            let stem = json.trim_end_matches(".json");
            let read = std::fs::read_to_string(place.fingerprint.join(json)).ok();
            let own = std::fs::read_to_string(place.fingerprint.join(stem)).ok();
            match read
                .and_then(|text| unit(&place.folder, stem, &text, own.as_deref(), mode, invoked))
            {
                Some(unit) => {
                    held[index].push(units.len());
                    units.push(unit);
                }
                None => {
                    unreadable.insert(index);
                }
            }
        }
    }
    let live = current(&units, |unit| {
        targets.is_some_and(|targets| removed(unit, targets))
    });
    // A place goes when it holds units, can read them all, and none is current.
    let stale: Vec<usize> = (0..found.len())
        .filter(|index| !unreadable.contains(index) && !held[*index].is_empty())
        .filter(|index| held[*index].iter().all(|unit| !live.contains(unit)))
        .collect();
    let mut plan = Plan {
        units: stale.len(),
        ..Plan::default()
    };
    let mut add = |path: PathBuf| {
        plan.bytes += size(&path);
        plan.paths.push(path);
    };
    for cache in names(&profile.join("incremental")) {
        let Some((krate, _)) = cache.rsplit_once('-') else {
            continue;
        };
        let path = profile.join("incremental").join(&cache);
        // A session's lock (`s-<start>-<random>.lock`) carries its start too.
        let start = names(&path)
            .iter()
            .filter_map(|session| session_start(session))
            .max();
        if start.is_some_and(|start| cache_superseded(krate, start, &units, &live)) {
            add(path);
        }
    }
    for index in stale {
        for path in &found[index].paths {
            add(path.clone());
        }
    }
    plan
}

/// Deletes what `plan` names: how many bytes went.
pub fn delete(plan: &Plan) -> u64 {
    let mut deleted = 0;
    for path in &plan.paths {
        let size = size(path);
        let gone = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        if gone.is_ok() {
            deleted += size;
        }
    }
    deleted
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// A file's size, or a folder's files' sizes summed; links are not followed.
fn size(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| size(&entry.path())).sum())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A second, one minute.
    fn at(seconds: u64) -> Option<SystemTime> {
        UNIX_EPOCH.checked_add(Duration::from_secs(1_794_000_000 + seconds))
    }

    /// A unit of `package` built as `stem` at `invoked`, with fingerprint `own`, depending on
    /// `dependencies` (name, fingerprint).
    fn unit_of(
        folder: &str,
        stem: &str,
        own: u64,
        dependencies: &[(&str, u64)],
        invoked: u64,
    ) -> Unit {
        let deps: Vec<String> = dependencies
            .iter()
            .map(|(name, value)| format!("[1, \"{name}\", false, {value}]"))
            .collect();
        let json = format!("{{\"features\":\"[]\",\"deps\":[{}]}}", deps.join(","));
        let hex: String = own
            .to_le_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        unit(folder, stem, &json, Some(&hex), "build", at(invoked)).unwrap()
    }

    /// Writes a unit's fingerprint folder into `profile` as Cargo does.
    pub(crate) fn write_unit(
        profile: &Path,
        folder: &str,
        stem: &str,
        json: &str,
        own: u64,
        invoked: u64,
    ) {
        let path = profile.join(".fingerprint").join(folder);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join(format!("{stem}.json")), json).unwrap();
        let hex: String = own
            .to_le_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        std::fs::write(path.join(stem), hex).unwrap();
        let stamp = path.join("invoked.timestamp");
        let file = std::fs::File::create(&stamp).unwrap();
        file.set_modified(at(invoked).unwrap()).unwrap();
    }

    /// One library built twice in `profile`, the older one's `.rlib` `size` bytes (sparse): the
    /// older build is the one a sweep deletes.
    pub(crate) fn replaced_build(profile: &Path, size: u64) {
        let deps = profile.join("deps");
        std::fs::create_dir_all(&deps).unwrap();
        let json = "{\"features\":\"[]\",\"deps\":[]}";
        write_unit(profile, "old-0000000000000001", "lib-old", json, 1, 0);
        write_unit(profile, "old-0000000000000002", "lib-old", json, 2, 10);
        let rlib = std::fs::File::create(deps.join("libold-0000000000000001.rlib")).unwrap();
        rlib.set_len(size).unwrap();
        std::fs::write(deps.join("libold-0000000000000002.rlib"), b"new").unwrap();
    }

    /// Writes a unit as Cargo 1.100 does, in `build/<package>/<hash>` with its fingerprint and
    /// the `outputs` Cargo wrote to `out`, each `size` bytes; with `run`, as a build script's run.
    pub(crate) fn write_nested_unit(
        profile: &Path,
        unit: (&str, &str, &str),
        own: u64,
        invoked: u64,
        outputs: &[&str],
        size: u64,
    ) {
        let (package, hash, stem) = unit;
        let folder = profile.join("build").join(package).join(hash);
        let fingerprint = folder.join("fingerprint");
        std::fs::create_dir_all(&fingerprint).unwrap();
        std::fs::write(
            fingerprint.join(format!("{stem}.json")),
            "{\"features\":\"[]\",\"deps\":[]}",
        )
        .unwrap();
        let hex: String = own
            .to_le_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        std::fs::write(fingerprint.join(stem), hex).unwrap();
        let stamp = std::fs::File::create(fingerprint.join("invoked.timestamp")).unwrap();
        stamp.set_modified(at(invoked).unwrap()).unwrap();
        std::fs::write(fingerprint.join(format!("output-{stem}")), b"").unwrap();
        std::fs::create_dir_all(folder.join("out")).unwrap();
        if stem.starts_with("run-build-script-") {
            std::fs::create_dir_all(folder.join("run")).unwrap();
        }
        for output in outputs {
            let file = std::fs::File::create(folder.join("out").join(output)).unwrap();
            file.set_len(size).unwrap();
        }
    }

    /// One library built twice as Cargo 1.100 builds, the older one's `.rlib` `size` bytes: the
    /// older build's folder is the one a sweep deletes.
    pub(crate) fn replaced_nested_build(profile: &Path, size: u64) {
        let old = ("old", "0000000000000001", "lib-old");
        write_nested_unit(profile, old, 1, 0, &["libold-0000000000000001.rlib"], size);
        let new = ("old", "0000000000000002", "lib-old");
        write_nested_unit(profile, new, 2, 10, &["libold-0000000000000002.rlib"], 3);
    }

    /// The paths of `plan` under `profile`, sorted, with one separator on every platform.
    fn relative(profile: &Path, plan: &Plan) -> Vec<String> {
        let mut paths: Vec<String> = plan
            .paths
            .iter()
            .map(|path| {
                let relative = path.strip_prefix(profile).unwrap();
                let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
                parts.join("/")
            })
            .collect();
        paths.sort();
        paths
    }

}
