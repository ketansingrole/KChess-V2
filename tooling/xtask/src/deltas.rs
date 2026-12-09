//! `deltas [dir]`: the update patches from the latest published releases to this one (release CI,
//! after `package`). For each of this machine's packages in `dir` and each of the `PREVIOUS`
//! newest published releases that shipped the same kind, it compares the files the old package
//! installs with the new one's, file by file (`crates/kchess-delta`), and writes
//! `<package stem>.from-<old version>.delta` beside the package. Nothing here knows which files
//! change: whatever differs is carried, so a release with a new engine has a larger patch.
//!
//! A patch that would save too little is left out; installations without a patch for their
//! version, or whose files do not match it, download the whole package as before.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use kchess_delta::{APPIMAGE, Arch, Asset, Node, Tree, Version, WINDOWS_INSTALLER};

use crate::util::{Result, output, root, run_with, say, version};

/// How many earlier releases each package gets a patch from: an app that missed a few releases
/// still updates by patch.
const PREVIOUS: usize = 3;
/// A patch is published only while it is at most this share of the whole package.
const WORTH: f64 = 0.75;

type Extras = Vec<(String, Vec<u8>)>;

/// A package installations update from, by its name: its kind, version and architecture.
fn package(name: &str) -> Option<(Asset, &str, Arch)> {
    Asset::parse(name).filter(|(kind, ..)| kind.patched())
}

/// The `count` newest published releases before `current`, newest first, from GitHub's release
/// list (`gh api …/releases`): `(version, asset names)`.
fn previous(
    current: &str,
    releases: &serde_json::Value,
    count: usize,
) -> Vec<(String, Vec<String>)> {
    let Some(now) = Version::parse(current) else {
        return Vec::new();
    };
    let mut found: Vec<(Version, Vec<String>)> = releases
        .as_array()
        .into_iter()
        .flatten()
        .filter(|release| release["draft"] != true && release["prerelease"] != true)
        .filter_map(|release| {
            let tag = release["tag_name"].as_str()?;
            let version = Version::of_release_tag(tag).filter(|version| *version < now)?;
            let assets = release["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|asset| asset["name"].as_str().map(str::to_string))
                .collect();
            Some((version, assets))
        })
        .collect();
    found.sort_by_key(|release| std::cmp::Reverse(release.0));
    found
        .into_iter()
        .take(count)
        .map(|(version, assets)| (version.to_string(), assets))
        .collect()
}

/// The bundle a macOS zip holds, its paths from inside `KChess.app`.
fn zip_tree(bytes: &[u8]) -> Result<Tree> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|cause| cause.to_string())?;
    let mut tree = Tree::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|cause| cause.to_string())?;
        let path = file
            .name()
            .map_err(|cause| cause.to_string())?
            .trim_end_matches('/')
            .to_string();
        // Resource forks `ditto` sequestered: the rebuilt bundle is checked by its signature.
        if path.starts_with("__MACOSX") || file.is_dir() {
            continue;
        }
        let mode = file.unix_mode().unwrap_or(0o644);
        let mut data = Vec::new();
        file.read_to_end(&mut data)
            .map_err(|cause| cause.to_string())?;
        let node = if mode & 0o170_000 == 0o120_000 {
            Node::Link(String::from_utf8_lossy(&data).to_string())
        } else {
            Node::File {
                data,
                executable: mode & 0o111 != 0,
            }
        };
        tree.insert(path, node);
    }
    let name = kchess_delta::installed::MAC_BUNDLE;
    let bundle = tree.under(name);
    if bundle.is_empty() {
        return Err(format!("The zip holds no {name}."));
    }
    Ok(bundle)
}

/// The AppImage as its one file.
fn appimage_tree(bytes: Vec<u8>) -> Tree {
    let mut tree = Tree::new();
    tree.insert(
        APPIMAGE,
        Node::File {
            data: bytes,
            executable: true,
        },
    );
    tree
}

/// Where a Windows installer read in `work` is installed.
fn installed_folder(work: &Path) -> PathBuf {
    // In the system's own separators: `root()` joins `target/package/…` with `/`, which a
    // Windows installer does not take in `/D=`, so it installed somewhere else.
    work.join("installed").components().collect()
}

/// The files the Windows installer at `installer` installs: it is run silently into a folder
/// of its own, so they are exactly what an installation holds. Its uninstaller, which every
/// installer writes for itself, is not one of them.
fn installed_tree(installer: &Path, work: &Path) -> Result<Tree> {
    let folder = installed_folder(work);
    let _ = std::fs::remove_dir_all(&folder);
    forget_installation()?;
    // `/D=` is the last argument, unquoted, as NSIS reads it.
    run_with(
        Command::new(installer)
            .arg("/S")
            .arg(format!("/D={}", folder.display())),
    )?;
    let nothing = || {
        format!(
            "{} installed nothing in {}.",
            installer.display(),
            folder.display()
        )
    };
    if !folder.is_dir() {
        return Err(nothing());
    }
    let uninstaller = crate::package::windows::uninstaller(crate::package::NAME);
    let tree = Tree::read(&folder, |path| path == uninstaller)
        .map_err(|cause| format!("{}: {cause}", folder.display()))?;
    if tree.is_empty() {
        return Err(nothing());
    }
    Ok(tree)
}

/// Forget the installation an earlier installer recorded (`Software\<GUID>`, per user), so the
/// next one installs where `/D=` says: an installer upgrades a recorded installation in place,
/// as it should on a person's machine, and NSIS takes `/D=` off the command line it reads. Only
/// the machines that make patches run installers (the Windows package job, a disposable runner).
/// A key already absent is forgotten; one `reg` could not delete is refused, since the
/// installer would then upgrade the recorded installation instead.
fn forget_installation() -> Result {
    if !cfg!(windows) {
        return Ok(());
    }
    let key = format!("HKCU\\Software\\{}", crate::package::GUID);
    let reg = |args: &[&str]| {
        Command::new("reg")
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    // Queried only when the delete failed.
    forgotten(&key, reg(&["delete", &key, "/f"]), || reg(&["query", &key]))
}

/// Whether the installation `key` is forgotten: deleted, or not there to delete.
fn forgotten(key: &str, deleted: bool, present: impl FnOnce() -> bool) -> Result {
    if deleted || !present() {
        Ok(())
    } else {
        Err(format!(
            "Could not delete {key}: the installer would upgrade the installation it records."
        ))
    }
}

/// A package's files, and what its patches carry beside them, read from `path`.
fn files(kind: Asset, path: &Path, work: &Path) -> Result<(Tree, Extras)> {
    let read = || std::fs::read(path).map_err(|cause| format!("{}: {cause}", path.display()));
    match kind {
        Asset::Deb => {
            let (tree, control) = crate::deb::read(&read()?)?;
            Ok((tree, vec![control]))
        }
        Asset::AppImage => Ok((appimage_tree(read()?), Vec::new())),
        Asset::MacZip => Ok((zip_tree(&read()?)?, Vec::new())),
        Asset::WindowsInstaller => Ok((installed_tree(path, work)?, Vec::new())),
        other => Err(format!("No installation updates from a {other:?}.")),
    }
}

/// What a Windows patch carries beside the files: the update installer packaging made.
fn windows_extras(version: &str) -> Result<Extras> {
    let identity = crate::package::Identity::new(version.to_string());
    let path = crate::package::windows::update_installer(&identity);
    let data = std::fs::read(&path).map_err(|cause| {
        format!(
            "{}: {cause} (run `cargo xtask package` first)",
            path.display()
        )
    })?;
    Ok(vec![(WINDOWS_INSTALLER.to_string(), data)])
}

fn report(name: &str, stats: &kchess_delta::Stats, package_size: u64, worth: bool) -> String {
    let mb = |bytes: u64| bytes as f64 / 1e6;
    format!(
        "{name}: {:.1} MB for a {:.1} MB package ({} files copied, {} patched, {} whole){}",
        mb(stats.delta_size),
        mb(package_size),
        stats.copied,
        stats.patched,
        stats.whole,
        if worth { "" } else { "; too large to publish" }
    )
}

/// Write the patch from `old` (release `from`) to `new` (`to`) as `delta`: only if it is worth
/// publishing, unless `only_worth` is false; whether it is worth it.
fn write(
    (from, to): (&str, &str),
    (old, new): (&Tree, &Tree),
    extras: &[(String, Vec<u8>)],
    package_size: u64,
    delta: &Path,
    only_worth: bool,
) -> Result<bool> {
    let mut out = Vec::new();
    let stats = kchess_delta::build(from, to, old, new, extras, &mut out)
        .map_err(|cause| cause.to_string())?;
    let name = delta
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let worth = (stats.delta_size as f64) <= WORTH * package_size as f64;
    say(&report(&name, &stats, package_size, worth));
    if worth || !only_worth {
        std::fs::write(delta, &out).map_err(|cause| cause.to_string())?;
    }
    Ok(worth)
}

/// `deltas --from <old package> <new package> [--stage <out>]`: one patch between two packages
/// on disk, written beside the new one (trying a patch by hand; Windows installers are installed
/// to read them). `--stage` then stages a Windows patch over the old installer's files as `apply`
/// does (the Windows upgrade test).
fn between(old_path: &Path, new_path: &Path, stage: Option<&Path>) -> Result {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let (old_name, new_name) = (name(old_path), name(new_path));
    let Some(((kind, to, arch), (_, from, _))) = package(&new_name)
        .zip(package(&old_name))
        .filter(|((kind, _, arch), (old_kind, _, old_arch))| (kind, arch) == (old_kind, old_arch))
    else {
        return Err("Both packages must be of one kind KChess releases.".into());
    };
    if stage.is_some() && kind != Asset::WindowsInstaller {
        return Err("Only a Windows patch is staged beside an installer.".into());
    }
    let work = root().join("target/package/deltas");
    let (old, _) = files(kind, old_path, &work.join(from))?;
    let (new, mut extras) = files(kind, new_path, &work.join(to))?;
    if kind == Asset::WindowsInstaller {
        extras.extend(windows_extras(to)?);
    }
    let size = std::fs::metadata(new_path)
        .map_err(|cause| cause.to_string())?
        .len();
    let delta = new_path.with_file_name(
        kind.patch(to, arch, from)
            .ok_or("A package without a patch name.")?,
    );
    write((from, to), (&old, &new), &extras, size, &delta, false)?;
    match stage {
        Some(out) => apply(&delta, &installed_folder(&work.join(from)), out),
        None => Ok(()),
    }
}

/// `deltas --apply <patch> <installed folder> <out>`: what the Windows updater stages from a
/// patch, with its own code (`kchess_delta::stage_windows`), so the Windows upgrade test runs
/// the update installer as an installed KChess does.
fn apply(delta: &Path, installed: &Path, out: &Path) -> Result {
    let text = |cause: kchess_delta::Error| cause.0;
    let mut patch = kchess_delta::Delta::open(delta).map_err(text)?;
    let _ = std::fs::remove_dir_all(out);
    kchess_delta::stage_windows(&mut patch, installed, out).map_err(text)?;
    say(&format!(
        "{} to {} staged in {}.",
        patch.header.from,
        patch.header.to,
        out.display()
    ));
    Ok(())
}

/// Fetches release `from`'s asset `name` into `folder` (`gh release download`).
type Download<'a> = &'a (dyn Fn(&str, &str, &Path) -> Result + Sync);

/// Write the patches to release `current`'s packages in `dir` from the newest of `releases`
/// (GitHub's release list) that shipped each, fetching their packages into `work` with
/// `download` unless they are already there; how many were worth writing.
fn patches(
    dir: &Path,
    current: &str,
    releases: &serde_json::Value,
    work: &Path,
    download: Download,
) -> Result<usize> {
    let packages: Vec<(Asset, Arch, PathBuf)> = std::fs::read_dir(dir)
        .map_err(|cause| format!("{}: {cause}", dir.display()))?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let (kind, _, arch) = package(&name).filter(|(_, version, _)| *version == current)?;
            Some((kind, arch, entry.path()))
        })
        .collect();
    if packages.is_empty() {
        return Err(format!("{} has no {current} packages.", dir.display()));
    }
    let earlier = previous(current, releases, PREVIOUS);
    let patch_package = |(kind, arch, path): &(Asset, Arch, PathBuf)| -> Result<usize> {
        let mut written = 0;
        let package_size = std::fs::metadata(path)
            .map_err(|cause| cause.to_string())?
            .len();
        let (new, mut extras) = files(*kind, path, &work.join(current))?;
        if *kind == Asset::WindowsInstaller {
            extras.extend(windows_extras(current)?);
        }
        for (from, assets) in &earlier {
            let old_name = kind.name(from, *arch);
            if !assets.contains(&old_name) {
                say(&format!("{from} has no {old_name}: no patch from it."));
                continue;
            }
            let folder = work.join(from);
            std::fs::create_dir_all(&folder).map_err(|cause| cause.to_string())?;
            let old_path = folder.join(&old_name);
            if !old_path.exists() {
                download(from, &old_name, &folder)?;
            }
            let (old, _) = files(*kind, &old_path, &folder)?;
            let delta = dir.join(
                kind.patch(current, *arch, from)
                    .ok_or("A package without a patch name.")?,
            );
            if write(
                (from, current),
                (&old, &new),
                &extras,
                package_size,
                &delta,
                true,
            )? {
                written += 1;
            }
        }
        Ok(written)
    };
    // The Linux release makes both formats. Their package names, downloaded files and
    // patches are distinct, and neither unpacks to disk or touches the Windows registry.
    // Keeping the bases serial within each format bounds memory use to two active patches.
    if let [first, second] = packages.as_slice()
        && matches!(
            (first.0, second.0),
            (Asset::AppImage, Asset::Deb) | (Asset::Deb, Asset::AppImage)
        )
    {
        return std::thread::scope(|scope| {
            let first = scope.spawn(|| patch_package(first));
            let second = patch_package(second);
            let first = first.join().map_err(|_| "Linux patch worker panicked.")?;
            Ok(first? + second?)
        });
    }
    packages.iter().map(patch_package).sum()
}

fn release_list() -> Result<serde_json::Value> {
    serde_json::from_str(&output(
        "gh",
        &[
            "api",
            &format!("repos/{}/releases?per_page=30", crate::util::repository()),
        ],
    )?)
    .map_err(|cause| format!("The release list could not be read: {cause}"))
}

fn previous_windows_release(current: &str, releases: &serde_json::Value) -> Result<String> {
    previous(current, releases, usize::MAX)
        .into_iter()
        .find(|(version, assets)| assets.contains(&Asset::WindowsInstaller.released(version)))
        .map(|(version, _)| format!("v{version}"))
        .ok_or_else(|| format!("No published Windows installer predates {current}."))
}

pub fn run(args: &[String]) -> Result {
    match args {
        [flag, old, new] if flag == "--from" => {
            return between(Path::new(old), Path::new(new), None);
        }
        [flag, old, new, stage, out] if flag == "--from" && stage == "--stage" => {
            return between(Path::new(old), Path::new(new), Some(Path::new(out)));
        }
        [flag, delta, installed, out] if flag == "--apply" => {
            return apply(Path::new(delta), Path::new(installed), Path::new(out));
        }
        [flag, version] if flag == "--previous-windows-release" => {
            println!("{}", previous_windows_release(version, &release_list()?)?);
            return Ok(());
        }
        _ => {}
    }
    let dir = args
        .first()
        .map_or_else(|| root().join("apps/gpui/dist"), PathBuf::from);
    if !dir.is_dir() {
        return Err(format!("{} is no folder of packages.", dir.display()));
    }
    let releases = release_list()?;
    let download = |from: &str, name: &str, folder: &Path| {
        run_with(
            Command::new("gh")
                .args([
                    "release",
                    "download",
                    &format!("v{from}"),
                    "--repo",
                    &crate::util::repository(),
                    "--pattern",
                    name,
                    "--dir",
                ])
                .arg(folder),
        )
    };
    let written = patches(
        &dir,
        &version()?,
        &releases,
        &root().join("target/package/deltas"),
        &download,
    )?;
    say(&format!(
        "{written} update patches written to {}.",
        dir.display()
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-deltas-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stand-in for an NSIS installer: `/S /D=<folder>` installs `app` as KChess.exe, a voice
    /// library and the uninstaller every installer writes for itself.
    #[cfg(unix)]
    fn fake_installer(path: &Path, app: &str) {
        let script = format!(
            "#!/bin/sh\nfor a; do case \"$a\" in /D=*) d=\"${{a#/D=}}\";; esac; done\n\
             mkdir -p \"$d/voice\"\nprintf {app} > \"$d/KChess.exe\"\nprintf v > \"$d/voice/x.dll\"\n\
             printf u > \"$d/Uninstall KChess.exe\"\n"
        );
        std::fs::write(path, script).unwrap();
        crate::package::executable(path).unwrap();
    }

}
