//! How an installed KChess updates itself, without its window: it checks the release feed
//! (GitHub releases of KChess), downloads the package it was installed from, checks it against
//! the release's `SHA256SUMS.txt` (itself signed with the release key, `update-key.pub`) and
//! against the running app's signature, and installs it on restart or when KChess quits: a new
//! bundle on macOS, the installer run silently on Windows, a new AppImage, or the .deb through
//! the package manager.
//!
//! Here: what an update is. Its parts: `download` (the feed and the package), `signing` (whose
//! build it is), `install` (putting it in place) and `patch` (a smaller download made from the
//! installed version). The app's `updates.rs` drives them from Settings and says where their log
//! lines go (`log::set`).
//!
//! Its own crate, apart from the app, so it is held to the libraries' rules (no `unwrap` outside
//! tests, the coverage floors) and its tests run without GPUI.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write the release feed as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use futures::StreamExt as _;
use kchess_contracts::Level;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::log::{IoResultExt as _, ResultExt as _};

/// Where the running KChess is installed (its bundle, its folder or its AppImage), when it was
/// installed from a KChess package, for Settings → Storage to measure.
pub fn install_path() -> Option<PathBuf> {
    install::installed().and_then(installed_files)
}

/// What `install` put on the disk: the .deb's executable sits in `/opt/KChess` with everything it
/// installed; every other package's path is its whole.
fn installed_files(install: Install) -> Option<PathBuf> {
    match install.package {
        Package::Deb => install.path.parent().map(Path::to_path_buf),
        Package::MacZip | Package::WindowsInstaller | Package::AppImage => Some(install.path),
    }
}

/// The programs an update runs on this computer, and the process the app it reopens waits for.
/// Apart from the code that runs them, so the tests give stand-ins for the ones this platform
/// lacks (`codesign` and `ditto` on macOS, PowerShell on Windows) and run every path on any.
pub(crate) struct Tools {
    /// Checks and describes a macOS bundle's signature.
    pub(crate) codesign: std::ffi::OsString,
    /// Reads a Windows program's Authenticode signature.
    pub(crate) powershell: std::ffi::OsString,
    /// Unpacks a macOS update's zip, keeping the bundle's links and attributes.
    pub(crate) ditto: std::ffi::OsString,
    /// Asks for an administrator's permission to run the package manager.
    pub(crate) elevate: std::ffi::OsString,
    /// The process whose exit a reopened app, and the .deb helper, wait for: this one.
    pub(crate) after: u32,
}

impl Tools {
    /// The platform's own programs, waiting for this process.
    pub(crate) fn system() -> Self {
        Self {
            codesign: "codesign".into(),
            powershell: "powershell".into(),
            ditto: "ditto".into(),
            elevate: "pkexec".into(),
            after: std::process::id(),
        }
    }
}

mod download;
mod install;
pub mod log;
mod patch;
mod signing;

use download::*;
pub use download::{
    Downloaded, Workspace, downloads_root, fetch_update, kept_folder, latest, on_runtime,
    prune_kept, recent,
};
use install::*;
pub use install::{
    InstallLock, apply, apply_on_quit, installed, last_install_error, leave_bridge_folder, tidy,
};
use signing::*;

use kchess_delta::{PREFIX, REPOSITORY, Version, sums};

/// How long a download waits for the server's next bytes before it counts as stopped.
const IDLE: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(30)
};

/// The kind of package KChess was installed from, which is the kind its updates come in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    /// The macOS .zip (the .dmg holds the same bundle): its `.app` takes the running one's place.
    MacZip,
    /// The Windows per-user installer, run silently over the installation.
    WindowsInstaller,
    /// The Linux AppImage: the new file replaces the running one.
    AppImage,
    /// The Linux .deb, installed by the package manager.
    Deb,
}

impl Package {
    /// What a build for this platform updates from when it is not installed (a test feed).
    pub fn for_platform() -> Option<Self> {
        Self::for_os(std::env::consts::OS)
    }

    /// What a build for `os` (as `std::env::consts::OS` names it) updates from.
    fn for_os(os: &str) -> Option<Self> {
        match os {
            "macos" => Some(Self::MacZip),
            "windows" => Some(Self::WindowsInstaller),
            "linux" => Some(Self::AppImage),
            _ => None,
        }
    }
}

/// Where the running app is installed, and from which kind of package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub package: Package,
    /// The `.app` bundle, the Windows install folder, the AppImage file, or the .deb's executable.
    pub path: PathBuf,
}

#[derive(Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: Option<String>,
    /// Its notes: its `WHATS_NEW.md` section's Markdown.
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
}

/// `vYYYY.M.C` or `YYYY.M.C` as a release, to compare releases.
pub fn parse_version(text: &str) -> Option<Version> {
    Version::of_tag(text)
}

/// This platform's `package` of a release, as the release names it
/// (`KChess-2026.10.12-linux-x86_64.AppImage`, `…-linux-amd64.deb`).
pub fn asset_name(version: &str, package: Package) -> Option<String> {
    use kchess_delta::Asset;
    let asset = match package {
        Package::MacZip => Asset::MacZip,
        Package::WindowsInstaller => Asset::WindowsInstaller,
        Package::AppImage => Asset::AppImage,
        Package::Deb => Asset::Deb,
    };
    Some(asset.name(version, kchess_delta::Arch::current()?))
}

/// Whether `signature` is `key`'s signature of the release's checksums `sums`.
pub(crate) fn sums_signed_by(key: &[u8], sums: &[u8], signature: &str) -> Result<(), String> {
    sums::verify(key, sums, signature).map_err(|unsigned| {
        match unsigned {
            sums::Unsigned::Unreadable => "The release's checksum signature could not be read",
            sums::Unsigned::NotTheKeys => "The release's checksums are not signed by KChess",
        }
        .to_string()
    })
}

/// The release to offer, with its version: one newer than `current` that has `package`.
pub fn offer(release: &Release, current: &str, package: Option<Package>) -> Option<String> {
    let version = release.tag_name.trim_start_matches('v');
    let newer = parse_version(version)
        .zip(parse_version(current))
        .is_some_and(|(latest, current)| latest > current);
    let name = asset_name(version, package?)?;
    (newer && release.assets.iter().any(|asset| asset.name == name)).then(|| version.to_string())
}

/// The published releases of `releases` after `current` and before `update`, newest first.
pub fn skipped(releases: Vec<Release>, current: &str, update: &str) -> Vec<Release> {
    let (Some(current), Some(update)) = (parse_version(current), parse_version(update)) else {
        return Vec::new();
    };
    let mut skipped: Vec<(Version, Release)> = releases
        .into_iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| Some((parse_version(&release.tag_name)?, release)))
        .filter(|(version, _)| current < *version && *version < update)
        .collect();
    skipped.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    skipped.dedup_by(|a, b| a.0 == b.0);
    skipped.into_iter().map(|(_, release)| release).collect()
}

/// An update's line in the log: what it found, fetched or installed.
fn log(message: &str) {
    log::write(Level::Info, "updates", message);
}

#[cfg(test)]
mod tests;
