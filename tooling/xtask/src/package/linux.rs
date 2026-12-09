//! Linux: an AppImage (made with appimagetool, pinned by its digest) and a `.deb` written here.
//!
//! The `.deb` keeps the Electron app's: package `kchess`, the app in `/opt/KChess`, the
//! `/usr/bin/kchess` link through update-alternatives, its desktop entry and icon, so installing
//! it (or Electron's updater) upgrades the Electron package in place and dpkg removes its files.

#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;

use kchess_delta::Asset;

use super::{Built, Identity};
use crate::deb::{ar, gzip, tarball, xz};
use crate::pinned::{APPIMAGE_RUNTIME, APPIMAGETOOL};
use crate::util::{Result, download, pinned, root, run_with, say};

/// What the app needs from the system (GPUI on X11 or Wayland with Vulkan, ALSA for sound).
const DEPENDS: &str = "libc6 (>= 2.35), libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, \
libvulkan1, libfontconfig1, libfreetype6, libx11-6, libx11-xcb1, libxcb1, libasound2t64 | libasound2, \
libdbus-1-3";

pub fn desktop_entry(identity: &Identity, exec: &str) -> String {
    format!(
        "[Desktop Entry]\nName={}\nExec={exec} %U\nTerminal=false\nType=Application\nIcon={}\nStartupWMClass={}\nComment={}\nCategories=Game;BoardGame;\n",
        identity.name,
        identity.linux_exe,
        identity.linux_exe,
        super::SYNOPSIS
    )
}

fn stage_folder(identity: &Identity, built: &Built, folder: &Path) -> Result {
    super::stage_folder(built, folder, identity.linux_exe)
}

fn appimage(identity: &Identity, built: &Built, stage: &Path, out: &Path) -> Result<PathBuf> {
    let tools = AppImageTools {
        cache: root().join("target/package"),
        appimagetool: (APPIMAGETOOL.url(), APPIMAGETOOL.sha256),
        runtime: (APPIMAGE_RUNTIME.url(), APPIMAGE_RUNTIME.sha256),
        fetch: download,
    };
    appimage_with(identity, built, stage, out, &tools)
}

/// Where the AppImage step keeps its pinned tools (`pinned.rs`), each as (URL, SHA-256), and how
/// it fetches them.
struct AppImageTools<F> {
    cache: PathBuf,
    appimagetool: (String, &'static str),
    runtime: (String, &'static str),
    fetch: F,
}

fn appimage_with(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
    tools: &AppImageTools<impl Fn(&str, &Path) -> Result>,
) -> Result<PathBuf> {
    let tool = tools.cache.join("appimagetool-x86_64.AppImage");
    let (url, sha256) = &tools.appimagetool;
    pinned(APPIMAGETOOL.name, url, sha256, &tool, &tools.fetch)?;
    super::executable(&tool)?;
    let runtime = tools.cache.join("appimage-runtime-x86_64");
    let (url, sha256) = &tools.runtime;
    pinned(APPIMAGE_RUNTIME.name, url, sha256, &runtime, &tools.fetch)?;
    let dir = stage.join("AppDir");
    stage_folder(identity, built, &dir)?;
    let icon = format!("{}.png", identity.linux_exe);
    std::fs::copy(root().join("apps/gpui/build/icon.png"), dir.join(&icon))
        .map_err(|cause| cause.to_string())?;
    std::os::unix::fs::symlink(&icon, dir.join(".DirIcon")).map_err(|cause| cause.to_string())?;
    std::fs::write(
        dir.join(format!("{}.desktop", identity.linux_exe)),
        desktop_entry(identity, identity.linux_exe),
    )
    .map_err(|cause| cause.to_string())?;
    let app_run = dir.join("AppRun");
    std::fs::write(
        &app_run,
        format!(
            "#!/bin/sh\nHERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nexec \"$HERE/{}\" \"$@\"\n",
            identity.linux_exe
        ),
    )
    .map_err(|cause| cause.to_string())?;
    super::executable(&app_run)?;
    let image = out.join(identity.asset(Asset::AppImage));
    say("Making the AppImage…");
    run_with(&mut appimagetool(&tool, &runtime, &dir, &image))?;
    Ok(image)
}

/// appimagetool making `image` from `dir` around the pinned `runtime`, so it downloads nothing.
fn appimagetool(tool: &Path, runtime: &Path, dir: &Path, image: &Path) -> Command {
    let mut command = Command::new(tool);
    command
        .arg("--no-appstream")
        .arg("--runtime-file")
        .arg(runtime)
        .arg(dir)
        .arg(image)
        .env("ARCH", "x86_64")
        // Runners have no FUSE: the tool runs from its own extracted files.
        .env("APPIMAGE_EXTRACT_AND_RUN", "1");
    command
}

pub fn control(identity: &Identity, installed_kb: u64) -> String {
    format!(
        "Package: {}\nVersion: {}\nArchitecture: amd64\nMaintainer: {}\nInstalled-Size: {installed_kb}\nDepends: {DEPENDS}\nSection: games\nPriority: optional\nHomepage: {}\nDescription: {}\n {}\nReplaces: kchess-electron\nConflicts: kchess-electron\n",
        identity.package,
        identity.version,
        super::AUTHOR,
        kchess_delta::WEBSITE,
        super::SYNOPSIS,
        super::DESCRIPTION
    )
}

fn deb(identity: &Identity, built: &Built, stage: &Path, out: &Path) -> Result<PathBuf> {
    let folder = stage.join("deb").join(identity.name);
    stage_folder(identity, built, &folder)?;
    let opt = format!("opt/{}", identity.name);
    let mut entries = Vec::new();
    let mut dirs = vec!["opt".to_string(), opt.clone(), format!("{opt}/voice")];
    let mut size = 0u64;
    for path in walk(&folder) {
        let relative = path
            .strip_prefix(&folder)
            .map_err(|cause| cause.to_string())?;
        let data = std::fs::read(&path).map_err(|cause| cause.to_string())?;
        size += data.len() as u64;
        let name = relative.to_string_lossy().replace('\\', "/");
        let mode = if name.ends_with(".txt") { 0o644 } else { 0o755 };
        entries.push((format!("{opt}/{name}"), data, mode));
    }
    let exec = format!("/opt/{}/{}", identity.name, identity.linux_exe);
    for dir in [
        "usr",
        "usr/share",
        "usr/share/applications",
        "usr/share/icons",
        "usr/share/icons/hicolor",
        "usr/share/icons/hicolor/512x512",
        "usr/share/icons/hicolor/512x512/apps",
    ] {
        dirs.push(dir.to_string());
    }
    entries.push((
        format!("usr/share/applications/{}.desktop", identity.linux_exe),
        desktop_entry(identity, &format!("\"{exec}\"")).into_bytes(),
        0o644,
    ));
    entries.push((
        format!(
            "usr/share/icons/hicolor/512x512/apps/{}.png",
            identity.linux_exe
        ),
        std::fs::read(root().join("apps/gpui/build/icon.png"))
            .map_err(|cause| cause.to_string())?,
        0o644,
    ));
    let cli = format!("/opt/{}/{}", identity.name, kchess_delta::installed::CLI);
    let cli_link = kchess_delta::installed::CLI;
    let postinst = format!(
        "#!/bin/sh\nset -e\nif type update-alternatives >/dev/null 2>&1; then\n  update-alternatives --install '/usr/bin/{exe}' '{exe}' '{exec}' 100 || ln -sf '{exec}' '/usr/bin/{exe}'\n  update-alternatives --install '/usr/bin/{cli_link}' '{cli_link}' '{cli}' 100 || ln -sf '{cli}' '/usr/bin/{cli_link}'\nelse\n  ln -sf '{exec}' '/usr/bin/{exe}'\n  ln -sf '{cli}' '/usr/bin/{cli_link}'\nfi\nif type update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || true; fi\n",
        exe = identity.linux_exe
    );
    let postrm = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = remove ] || [ \"$1\" = purge ]; then\n  if type update-alternatives >/dev/null 2>&1; then\n    update-alternatives --remove '{exe}' '{exec}' || true\n    update-alternatives --remove '{cli_link}' '{cli}' || true\n  fi\n  rm -f '/usr/bin/{exe}' '/usr/bin/{cli_link}'\nfi\n",
        exe = identity.linux_exe
    );
    let data = xz(&tarball(&entries, &dirs)?)?;
    let control = gzip(&tarball(
        &[
            (
                "control".into(),
                control(identity, size / 1024).into_bytes(),
                0o644,
            ),
            ("postinst".into(), postinst.into_bytes(), 0o755),
            ("postrm".into(), postrm.into_bytes(), 0o755),
        ],
        &[],
    )?)?;
    let package = out.join(identity.asset(Asset::Deb));
    say("Making the .deb…");
    std::fs::write(
        &package,
        ar(&[
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", &control),
            ("data.tar.xz", &data),
        ]),
    )
    .map_err(|cause| cause.to_string())?;
    Ok(package)
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path))
        } else {
            files.push(path)
        }
    }
    files.sort();
    files
}

pub fn package(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
) -> Result<Vec<PathBuf>> {
    if std::env::consts::ARCH != "x86_64" {
        return Err("Linux packages are x64 only.".into());
    }
    let image = appimage(identity, built, stage, out)?;
    let deb = deb(identity, built, stage, out)?;
    Ok(vec![image, deb])
}

/// The Snap's recipe: the staged app folder dumped into the Snap, with the GNOME extension for the
/// desktop libraries and Mesa's Vulkan drivers for GPUI. Its name, plugs and confinement are the
/// Electron Snap's, and its profile (`$SNAP_USER_DATA/.config/KChess`) is the same folder, so the
/// store's update replaces the Electron Snap with this app and keeps everything.
pub fn snapcraft_yaml(version: &str) -> String {
    format!(
        r#"name: kchess
title: KChess
version: '{version}'
summary: Play, study and improve at chess with Stockfish and Lichess
description: |
  {}
base: core24
grade: stable
confinement: strict
license: GPL-3.0-or-later
website: {website}
source-code: {source}
issues: {issues}
contact: {issues}
platforms:
  amd64:

apps:
  kchess:
    command: app/kchess
    extensions: [gnome]
    desktop: app/kchess.desktop
    # Open KChess when you log in: snapd starts the entry the app writes in the snap's own
    # `$XDG_CONFIG_HOME/autostart` (`apps/gpui/src/background.rs`).
    autostart: kchess.desktop
    plugs:
      - desktop
      - desktop-legacy
      # The system tray icon: StatusNotifierItem on the session bus.
      - unity7
      - home
      - x11
      - wayland
      - network
      - network-bind
      - opengl
      - audio-playback
      - audio-record
      - password-manager-service

parts:
  kchess:
    plugin: dump
    source: app
    organize:
      '*': app/
    stage-packages:
      - libvulkan1
      - mesa-vulkan-drivers
      - libxkbcommon-x11-0
      - libx11-xcb1
      - libasound2t64
"#,
        super::DESCRIPTION,
        website = kchess_delta::WEBSITE,
        source = kchess_delta::SOURCE,
        issues = kchess_delta::ISSUES,
    )
}

/// snapcraft's pack of the staged project. CI packs straight on its Ubuntu 24.04 runner, the Snap's
/// own base (`KCHESS_SNAP_DESTRUCTIVE=1`), as root, since snapcraft installs the stage packages
/// with apt. In LXD, each run also downloaded Ubuntu's image to create the build instance (196
/// builds to 2026-11-10: 1.5 minutes as a rule, 21 once) and fetched the packages from Ubuntu's
/// archive rather than the runner's mirror. Elsewhere snapcraft chooses its build environment.
fn snapcraft_pack(destructive: Option<&str>) -> Command {
    let destructive = destructive == Some("1");
    let mut command = if destructive {
        let mut sudo = Command::new("sudo");
        sudo.arg("snapcraft");
        sudo
    } else {
        Command::new("snapcraft")
    };
    command.args(["pack", "--output", "kchess.snap"]);
    if destructive {
        command.arg("--destructive-mode");
    }
    command
}

fn snap(identity: &Identity, built: &Built, stage: &Path, out: &Path) -> Result<PathBuf> {
    let project = stage.join("snap");
    let app = project.join("app");
    stage_folder(identity, built, &app)?;
    std::fs::copy(
        root().join("apps/gpui/build/icon.png"),
        app.join("kchess.png"),
    )
    .map_err(|cause| cause.to_string())?;
    let entry =
        desktop_entry(identity, "kchess").replace("Icon=kchess", "Icon=${SNAP}/app/kchess.png");
    std::fs::write(app.join("kchess.desktop"), entry).map_err(|cause| cause.to_string())?;
    std::fs::create_dir_all(project.join("snap")).map_err(|cause| cause.to_string())?;
    std::fs::write(
        project.join("snap/snapcraft.yaml"),
        snapcraft_yaml(&identity.version),
    )
    .map_err(|cause| cause.to_string())?;
    let package = out.join(identity.asset(Asset::Snap));
    say("Making the Snap…");
    // snapcraft writes only inside its project folder; the package is moved out afterwards.
    let packed = project.join("kchess.snap");
    let mut snapcraft = snapcraft_pack(std::env::var("KCHESS_SNAP_DESTRUCTIVE").ok().as_deref());
    let status = snapcraft
        .current_dir(&project)
        .status()
        .map_err(|cause| format!("Could not run snapcraft: {cause}"))?;
    if !status.success() {
        return Err(format!("snapcraft failed ({status})."));
    }
    std::fs::rename(&packed, &package)
        .or_else(|_| std::fs::copy(&packed, &package).map(|_| ()))
        .map_err(|cause| format!("Cannot move the Snap to {}: {cause}", package.display()))?;
    Ok(package)
}

pub fn package_snap(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
) -> Result<Vec<PathBuf>> {
    snap(identity, built, stage, out).map(|snap| vec![snap])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(bytes: &[u8]) -> &'static str {
        kchess_delta::digest(bytes).leak()
    }

    #[test]
    fn the_appimage_pins_name_fixed_releases() {
        for pin in [APPIMAGETOOL, APPIMAGE_RUNTIME] {
            assert!(
                !pin.url().contains("/continuous/"),
                "{} is a moving release",
                pin.url()
            );
        }
    }

}
