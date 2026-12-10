//! The Stockfish KChess downloads and owns: install state, the verified download of the latest official release,
//! and the atomic replacement of the working engine.
//!
//! Replacement goes through an `EngineHandoff`: the host stops the engine owners and waits until
//! none holds the executable, the new files are renamed into place, then the handoff resumes.
//! A failed download, digest, archive or probe leaves the working engine and its VERSION
//! untouched.

#[cfg(test)]
mod tests;

use kchess_contracts::CoreEvent;
use std::fs;
use std::future::Future;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use super::uci::{EngineHub, UciController};
use crate::archive::{self, Refusal};
use crate::download;
use crate::host::{Host, Level};
use crate::usage::{Meter, Unmetered};
use kchess_contracts::error::{CoreError, Result};
use kchess_delta::hex;

/// The GitHub endpoint for the latest official Stockfish release.
pub const RELEASE_URL: &str = crate::sources::STOCKFISH.url;
/// Where every official asset downloads from: `<tag>/<asset name>` follows.
const DOWNLOAD_BASE: &str = crate::sources::STOCKFISH_DOWNLOADS;

pub(crate) use kchess_upstream::stockfish::{PinnedRelease, SHIPPED};

/// Whether `url` may be downloaded for `asset` of release `tag`, found at `release_url`: an
/// official release's asset comes from the official repository's downloads alone, whatever
/// address the release metadata named. A test endpoint serves its own.
fn download_allowed(release_url: &str, tag: &str, asset: &str, url: &str) -> bool {
    let official =
        release_url == RELEASE_URL || release_url.starts_with(crate::sources::STOCKFISH_TAGS);
    !official || url == format!("{DOWNLOAD_BASE}{tag}/{asset}")
}

/// The release endpoint of one tag.
pub(crate) fn tag_url(tag: &str) -> String {
    format!("{}{tag}", crate::sources::STOCKFISH_TAGS)
}

/// Larger downloads are refused, both up front and while streaming.
pub(crate) const MAX_DOWNLOAD_BYTES: u64 = 300 * 1024 * 1024;
/// Total uncompressed size an archive may expand to (zip bombs).
pub(crate) const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;
const RELEASE_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const VERSION_FILE: &str = "VERSION";

const COULD_NOT_START: kchess_contracts::said::Said =
    kchess_contracts::said::THE_DOWNLOADED_STOCKFISH_COULD_NOT_START_THE;

/// The executable name of the managed engine on this host.
pub(crate) fn executable_name() -> &'static str {
    if cfg!(windows) {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

/// The directory of the managed engine: the platform's override, else `engines/stockfish/current`
/// under the data directory.
pub fn default_dir(data_dir: &Path, managed_override: Option<&Path>) -> PathBuf {
    managed_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| data_dir.join("engines").join("stockfish").join("current"))
}

/// The running platform as the asset choice names it (`darwin`, `win32`, `linux`). Unsupported
/// values map to "", which matches no asset.
pub(crate) fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "win32",
        _ => "",
    }
}

pub(crate) fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        _ => "",
    }
}

/// The platform an install selects its asset for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub platform: &'static str,
    pub arch: &'static str,
}

impl Target {
    pub fn current() -> Target {
        Target {
            platform: node_platform(),
            arch: node_arch(),
        }
    }
}

/// Whether a download is offered here: the platforms and architectures with official builds.
pub(crate) fn can_download(platform: &str, arch: &str) -> bool {
    ["darwin", "win32", "linux"].contains(&platform) && ["arm64", "x64"].contains(&arch)
}

/// Host-supplied values for one managed engine directory. The defaults are the GitHub endpoint,
/// the running platform, no handoff and the default exit deadline.
pub struct ManagedLocation {
    /// Directory holding the downloaded engine. Tests point this at a temporary folder.
    pub dir: PathBuf,
    /// The "latest release" endpoint. Tests point this at a local server.
    pub release_url: String,
    /// Sent with the release check only (never the download), so packaging on shared CI
    /// runners is not refused by GitHub's anonymous rate limit. The app sends none.
    pub github_token: Option<String>,
    pub target: Target,
    /// Suspends engine owners while the verified replacement is published.
    pub handoff: Option<Arc<dyn EngineHandoff>>,
    /// Cancels a running install.
    pub cancel: CancellationToken,
    /// How long the handoff may take to stop the owners before the install fails.
    pub exit_deadline: Duration,
    /// A release fixed in source (`SHIPPED`): only its tag and its digests are accepted.
    pub pinned: Option<&'static PinnedRelease>,
    /// Where the download's traffic is counted.
    pub meter: Arc<dyn Meter>,
    /// Held by the replacement's last step, which outlives a call dropped as it runs: a core
    /// closing waits for it before it lets the profile go (`Core::tracker`).
    pub keep_alive: Option<tokio_util::task::task_tracker::TaskTrackerToken>,
}

impl ManagedLocation {
    pub fn new(dir: PathBuf) -> ManagedLocation {
        ManagedLocation {
            dir,
            release_url: RELEASE_URL.to_string(),
            github_token: None,
            target: Target::current(),
            handoff: None,
            cancel: CancellationToken::new(),
            exit_deadline: super::uci::EXIT_DEADLINE,
            pinned: None,
            meter: Arc::new(Unmetered),
            keep_alive: None,
        }
    }

    /// The release KChess ships (`SHIPPED`), fetched by its tag.
    pub fn shipped(dir: PathBuf) -> ManagedLocation {
        ManagedLocation {
            release_url: tag_url(SHIPPED.tag),
            pinned: Some(&SHIPPED),
            ..ManagedLocation::new(dir)
        }
    }
}

/// Keeps engine owners from starting. `suspend` resolves once none holds the executable; the
/// returned guard lets them start again when it is dropped.
pub trait EngineHandoff: Send + Sync {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>>;
}

/// Held for the duration of one replacement; dropping it resumes the engine owners.
pub(crate) type EngineGuard = Box<dyn Send>;

pub(crate) use kchess_contracts::types::EngineManaged as ManagedEngine;

/// The result of `install_managed_engine`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub installed: bool,
    pub path: PathBuf,
    pub version: String,
    /// False when the installed engine already matched the latest release and nothing was downloaded.
    pub updated: bool,
}

/// One asset of a GitHub release. Fields the install checks are optional so that a malformed
/// entry is skipped rather than failing the whole release.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ReleaseAsset {
    pub name: String,
    #[serde(default)]
    pub browser_download_url: Option<String>,
    #[serde(default)]
    pub size: Option<f64>,
    #[serde(default)]
    pub digest: Option<String>,
}

/// The Stockfish directory's install state. The version is the recorded release tag, if any.
pub(crate) async fn managed_engine(host: &dyn Host, dir: &Path) -> ManagedEngine {
    let path = dir.join(executable_name());
    let bytes = match tokio::fs::metadata(&path).await {
        Ok(metadata) if metadata.is_file() => metadata.len(),
        Ok(_) => return absent(&path),
        Err(cause) => {
            host.log(
                Level::Debug,
                "managed-engine",
                &format!("Managed engine check failed: {} {cause}", dir.display()),
            );
            return absent(&path);
        }
    };
    let version = tokio::fs::read_to_string(dir.join(VERSION_FILE))
        .await
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    ManagedEngine {
        installed: true,
        path: path.to_string_lossy().into_owned(),
        version,
        bytes,
    }
}

fn absent(path: &Path) -> ManagedEngine {
    ManagedEngine {
        installed: false,
        path: path.to_string_lossy().into_owned(),
        version: None,
        bytes: 0,
    }
}

/// Physical engine directories may be shared by profiles; mutations of one directory are
/// serialized. The map keeps only weak references, so idle directories are forgotten.
///
/// One writer per directory per process; executables are not shared across profiles:
/// file mutation holds the per-directory lock, but engine suspension (`EngineHub`,
/// per-core) does not. A second core's warm engine can hold the executable open
/// while the first core replaces it (Windows rename failure). Do not point two
/// live profiles at the same `managed_engine_dir` with a warm engine running.
fn dir_lock(dir: &Path) -> Arc<AsyncMutex<()>> {
    static LOCKS: crate::tasks::KeyedLocks<PathBuf> = crate::tasks::KeyedLocks::new();
    LOCKS.of(dir.to_path_buf())
}

/// Remove the downloaded engine. Bundled and user-picked engines are never touched.
pub async fn delete_managed_engine(host: &dyn Host, location: &ManagedLocation) -> Result<()> {
    let result = delete(location).await;
    log_mutation_failure(host, &location.dir, &result);
    result
}

/// The removal, as the install commits its renames: a blocking task owns the folder lock, the
/// engines' suspension and the core's call tracker, so all three last until the folder is
/// gone even when the call is dropped (its connection closed). Dropped with the call, they let
/// a reinstall, or the next core, in while the folder was still being removed.
async fn delete(location: &ManagedLocation) -> Result<()> {
    let held = dir_lock(&location.dir).lock_owned().await;
    let suspended = match &location.handoff {
        Some(handoff) => Some(
            tokio::time::timeout(location.exit_deadline, handoff.suspend())
                .await
                .map_err(|_| CoreError::new(super::uci::EXIT_TIMEOUT_MESSAGE))??,
        ),
        None => None,
    };
    let dir = location.dir.clone();
    let keep_alive = location.keep_alive.clone();
    tokio::task::spawn_blocking(move || {
        let _guards = (held, suspended, keep_alive);
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(cause) => Err(CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_DELETE_THE_STOCKFISH_FOLDER,
                cause,
            )),
        }
    })
    .await
    .map_err(|cause| {
        CoreError::new(
            kchess_contracts::said::COULD_NOT_DELETE_THE_STOCKFISH_FOLDER_STOPPED_PARTWAY,
        )
        .with_cause(cause)
    })?
}

/// Install the latest official native build, verified against the digest GitHub publishes.
/// Checks the latest release first and downloads nothing when the installed engine is already
/// that version.
pub async fn install_managed_engine(
    host: &dyn Host,
    location: &ManagedLocation,
) -> Result<InstallResult> {
    let held = dir_lock(&location.dir).lock_owned().await;
    let result = install(host, location, held).await;
    log_mutation_failure(host, &location.dir, &result);
    result
}

fn log_mutation_failure<T>(host: &dyn Host, dir: &Path, result: &Result<T>) {
    if let Err(error) = result {
        host.log(
            Level::Debug,
            "managed-engine",
            &format!(
                "Engine mutation failed: {} {}",
                dir.display(),
                error.message
            ),
        );
    }
}

fn received_whole(download: &Download, received: u64, digest: &str) -> Result<()> {
    if received as f64 != download.size {
        return Err(CoreError::new(
            kchess_contracts::said::STOCKFISH_DOWNLOAD_WAS_INCOMPLETE,
        ));
    }
    if digest != download.digest {
        return Err(CoreError::new(
            kchess_contracts::said::STOCKFISH_DOWNLOAD_FAILED_ITS_SHA_256_CHECK,
        ));
    }
    Ok(())
}

async fn install(
    host: &dyn Host,
    location: &ManagedLocation,
    held: tokio::sync::OwnedMutexGuard<()>,
) -> Result<InstallResult> {
    if kchess_host::app_store() {
        return Err(CoreError::new(
            kchess_contracts::said::THE_APP_STORE_VERSION_USES_THE_STOCKFISH,
        ));
    }
    let dir = location.dir.clone();
    let cancel = &location.cancel;
    let client = download::client(host, None).map_err(|cause| {
        CoreError::new(kchess_contracts::said::COULD_NOT_START_THE_STOCKFISH_DOWNLOAD_NO_CONNECTION)
            .with_cause(cause)
    })?;

    let release = fetch_release(
        &*location.meter,
        &client,
        &location.release_url,
        location.github_token.as_deref(),
        cancel,
    )
    .await?;
    let current = managed_engine(host, &dir).await;
    if current.installed && current.version.as_deref() == Some(release.tag.as_str()) {
        return Ok(InstallResult {
            installed: true,
            path: current.path.into(),
            version: release.tag,
            updated: false,
        });
    }
    let download = choose_download(location, &release)?;

    let staging = tempfile::Builder::new()
        .prefix("kchess-stockfish-")
        .tempdir()
        .map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_CREATE_A_STAGING_FOLDER,
                cause,
            )
        })?;
    let archive = staging.path().join(&download.name);
    let (digest, received) =
        download_archive(&*location.meter, &client, &download.url, &archive, cancel).await?;
    received_whole(&download, received, &digest)?;
    let kind = archive_kind(&download.name)
        .ok_or_else(|| CoreError::new(kchess_contracts::said::UNSUPPORTED_STOCKFISH_ARCHIVE))?;

    let extracted = staging.path().join("extracted");
    let source = extract_engine(kind, archive, extracted).await?;

    tokio::fs::create_dir_all(&dir).await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_CREATE_THE_STOCKFISH_FOLDER,
            cause,
        )
    })?;
    let path = dir.join(executable_name());
    let pending = dir.join(format!("{}.pending", executable_name()));
    let pending_version = dir.join(format!("{VERSION_FILE}.pending"));
    let version_text = format!("{}\n", release.tag);
    let prepared = async {
        let (from, to) = (source.clone(), pending.clone());
        tokio::task::spawn_blocking(move || kchess_host::executables::copy_executable(&from, &to))
            .await
            .map_err(std::io::Error::other)
            .and_then(|copied| copied)
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_EXECUTABLE,
                    cause,
                )
            })?;
        set_executable(&pending)?;
        // Verify UCI before replacing the working engine; this catches wrong architecture and
        // broken downloads.
        probe_engine(&pending).await?;
        tokio::fs::write(&pending_version, &version_text)
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_VERSION,
                    cause,
                )
            })
    }
    .await;
    if let Err(error) = prepared {
        discard(&[pending, pending_version]).await;
        return Err(error);
    }

    publish(location, held, pending, pending_version, &path).await?;
    Ok(InstallResult {
        installed: true,
        path,
        version: release.tag,
        updated: true,
    })
}

/// The Stockfish download a release offers for this platform, after the metadata checks: the
/// pinned asset and digest when the release is pinned, otherwise the best asset and the digest
/// GitHub gives for it.
struct Download {
    name: String,
    url: String,
    size: f64,
    /// The SHA-256 the archive must have, in lowercase hex.
    digest: String,
}

fn choose_download(location: &ManagedLocation, release: &Release) -> Result<Download> {
    let pin = match location.pinned {
        Some(pinned) => {
            if release.tag != pinned.tag {
                return Err(CoreError::new(
                    kchess_contracts::said::github_answered_stockfish_for_the_pinned(
                        release.tag.clone(),
                        pinned.tag.to_string(),
                    ),
                ));
            }
            let entry = pinned
                .assets
                .iter()
                .find(|(platform, arch, _, _)| {
                    *platform == location.target.platform && *arch == location.target.arch
                })
                .ok_or_else(|| {
                    CoreError::new(
                        kchess_contracts::said::NO_PINNED_STOCKFISH_DOWNLOAD_FOR_THIS_PLATFORM,
                    )
                })?;
            Some((entry.2, entry.3))
        }
        None => None,
    };
    let asset = match pin {
        Some((name, _)) => release.assets.iter().find(|asset| asset.name == name),
        None => pick_stockfish_asset(
            &release.assets,
            location.target.platform,
            location.target.arch,
        ),
    }
    .ok_or_else(|| {
        CoreError::new(kchess_contracts::said::NO_COMPATIBLE_OFFICIAL_STOCKFISH_DOWNLOAD_WAS_FOUND)
    })?
    .clone();
    let (Some(url), Some(size)) = (asset.browser_download_url.clone(), asset.size) else {
        return Err(CoreError::new(
            kchess_contracts::said::INVALID_STOCKFISH_DOWNLOAD_METADATA,
        ));
    };
    if !size.is_finite() || !is_plain_file_name(&asset.name) {
        return Err(CoreError::new(
            kchess_contracts::said::INVALID_STOCKFISH_DOWNLOAD_METADATA,
        ));
    }
    if !download_allowed(&location.release_url, &release.tag, &asset.name, &url) {
        return Err(CoreError::new(
            kchess_contracts::said::THE_STOCKFISH_DOWNLOAD_IS_NOT_FROM_THE,
        ));
    }
    let digest = match pin {
        Some((_, digest)) => digest.to_string(),
        None => expected_digest(asset.digest.as_deref()).ok_or_else(|| {
            CoreError::new(kchess_contracts::said::THE_STOCKFISH_RELEASE_HAS_NO_SHA_256)
        })?,
    };
    if size > MAX_DOWNLOAD_BYTES as f64 {
        return Err(DOWNLOAD_WORDING.too_large());
    }
    Ok(Download {
        name: asset.name,
        url,
        size,
        digest,
    })
}

/// Puts the staged executable and its VERSION in place of the working ones, with the engine
/// owners suspended; the staged files are removed when that fails.
async fn publish(
    location: &ManagedLocation,
    held: tokio::sync::OwnedMutexGuard<()>,
    pending: PathBuf,
    pending_version: PathBuf,
    path: &Path,
) -> Result<()> {
    // The engine owners stay suspended, and the folder locked, until both renames are done: the
    // blocking task owns the guards, and finishes even when this call is dropped between them
    // (its connection closed), so the executable and its VERSION are replaced together. It holds
    // the core's call tracker too: a core closing meanwhile let its profile go while the
    // renames still ran, and the next core opened it half replaced.
    let suspended = match &location.handoff {
        Some(handoff) => {
            let suspended = tokio::time::timeout(location.exit_deadline, handoff.suspend())
                .await
                .map_err(|_| CoreError::new(super::uci::EXIT_TIMEOUT_MESSAGE))
                .and_then(|suspended| suspended);
            match suspended {
                Ok(suspended) => Some(suspended),
                Err(error) => {
                    discard(&[pending, pending_version]).await;
                    return Err(error);
                }
            }
        }
        None => None,
    };
    let renamed = {
        let (pending, path) = (pending.clone(), path.to_path_buf());
        let (pending_version, version_path) =
            (pending_version.clone(), location.dir.join(VERSION_FILE));
        let keep_alive = location.keep_alive.clone();
        tokio::task::spawn_blocking(move || {
            let _guards = (held, suspended, keep_alive);
            std::fs::rename(&pending, &path).map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_REPLACE_THE_STOCKFISH_EXECUTABLE,
                    cause,
                )
            })?;
            std::fs::rename(&pending_version, &version_path).map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_RECORD_THE_STOCKFISH_VERSION,
                    cause,
                )
            })
        })
    };
    let committed = renamed
        .await
        .map_err(|cause| {
            CoreError::new(
                kchess_contracts::said::COULD_NOT_REPLACE_THE_STOCKFISH_EXECUTABLE_STOPPED_PARTWAY,
            )
            .with_cause(cause)
        })
        .and_then(|renamed| renamed);
    if let Err(error) = committed {
        discard(&[pending, pending_version]).await;
        return Err(error);
    }
    Ok(())
}

/// The release tag and its assets, after the metadata checks.
struct Release {
    tag: String,
    assets: Vec<ReleaseAsset>,
}

/// How the release check words its failures.
static RELEASE_WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::THE_LIST_OF_STOCKFISH_RELEASES,
    from: kchess_contracts::said::GITHUB,
};

/// How the download words its failures.
static DOWNLOAD_WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::STOCKFISH,
    from: kchess_contracts::said::GITHUB,
};

/// The most the release metadata may take.
const MAX_RELEASE_BYTES: u64 = 10 * 1024 * 1024;

fn usage(meter: &dyn Meter) -> download::Usage<'_> {
    download::Usage {
        meter,
        kind: kchess_contracts::types::UsageKind::Other,
    }
}

async fn fetch_release(
    meter: &dyn Meter,
    client: &crate::net::Http,
    url: &str,
    token: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Release> {
    let request = || {
        let request = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json");
        match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    };
    let limits = download::Limits {
        max_bytes: MAX_RELEASE_BYTES,
        deadline: Some(tokio::time::Instant::now() + RELEASE_TIMEOUT),
    };
    let body = download::open(
        client,
        request,
        limits,
        cancel,
        usage(meter),
        &RELEASE_WORDING,
    )
    .await?
    .bytes()
    .await?;
    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| CoreError::new(kchess_contracts::said::INVALID_STOCKFISH_RELEASE_METADATA))?;
    let tag = value.get("tag_name").and_then(Value::as_str);
    let assets = value.get("assets").and_then(Value::as_array);
    let (Some(tag), Some(assets)) = (tag, assets) else {
        return Err(CoreError::new(
            kchess_contracts::said::INVALID_STOCKFISH_RELEASE_METADATA,
        ));
    };
    let assets = assets
        .iter()
        .filter_map(|asset| serde_json::from_value::<ReleaseAsset>(asset.clone()).ok())
        .collect();
    Ok(Release {
        tag: tag.to_string(),
        assets,
    })
}

/// Streams the download into `archive`, hashing as it goes: its digest and the bytes kept.
async fn download_archive(
    meter: &dyn Meter,
    client: &crate::net::Http,
    url: &str,
    archive: &Path,
    cancel: &CancellationToken,
) -> Result<(String, u64)> {
    let limits = download::Limits {
        max_bytes: MAX_DOWNLOAD_BYTES,
        deadline: Some(tokio::time::Instant::now() + DOWNLOAD_TIMEOUT),
    };
    let mut body = download::open(
        client,
        || client.get(url),
        limits,
        cancel,
        usage(meter),
        &DOWNLOAD_WORDING,
    )
    .await?;
    let mut file = tokio::fs::File::create(archive).await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_DOWNLOAD,
            cause,
        )
    })?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = body.next().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_DOWNLOAD,
                cause,
            )
        })?;
    }
    file.flush().await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_DOWNLOAD,
            cause,
        )
    })?;
    Ok((hex(&hasher.finalize()), body.received()))
}

/// The lowercase hex digest from GitHub's `sha256:<hex>` form, or `None` if absent or malformed.
fn expected_digest(digest: Option<&str>) -> Option<String> {
    let lower = digest?.to_ascii_lowercase();
    let hex = lower.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_string())
}

/// A release asset name that is one path component, so it can name a file in the staging folder.
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    TarGz,
    Tar,
}

/// The archive formats the install extracts (`.zip`, `.tar.gz`, `.tgz`, `.tar`), case-insensitively.
fn archive_kind(name: &str) -> Option<ArchiveKind> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        Some(ArchiveKind::Zip)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Some(ArchiveKind::TarGz)
    } else if lower.ends_with(".tar") {
        Some(ArchiveKind::Tar)
    } else {
        None
    }
}

/// Extract the archive and locate the engine executable inside it, off the async runtime. On
/// timeout the extraction is told to stop at its next member and awaited, so nothing writes to
/// the staging folder once this returns.
async fn extract_engine(
    kind: ArchiveKind,
    archive: PathBuf,
    extracted: PathBuf,
) -> Result<PathBuf> {
    let stop = CancellationToken::new();
    let flag = stop.clone();
    let mut work = tokio::task::spawn_blocking(move || -> Result<Option<PathBuf>> {
        extract(kind, &archive, &extracted, Some(&flag))?;
        find_binary(&extracted)
    });
    let failed =
        || CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_COULD_NOT_BE_EXTRACTED);
    let found = match tokio::time::timeout(EXTRACT_TIMEOUT, &mut work).await {
        Ok(joined) => joined.map_err(|_| failed())??,
        Err(_) => {
            stop.cancel();
            let _ = work.await;
            return Err(failed());
        }
    };
    found.ok_or_else(|| {
        CoreError::new(kchess_contracts::said::STOCKFISH_EXECUTABLE_WAS_MISSING_FROM_THE_RELEASE)
    })
}

/// Extract `archive` into `root`: regular files and folders only, each strictly inside `root`.
fn extract(
    kind: ArchiveKind,
    archive: &Path,
    root: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    fs::create_dir_all(root).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_EXTRACT_THE_STOCKFISH_ARCHIVE,
            cause,
        )
    })?;
    let file = fs::File::open(archive).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_STOCKFISH_ARCHIVE,
            cause,
        )
    })?;
    let to = archive::Unpack {
        root,
        budget: MAX_EXTRACTED_BYTES,
        prefix: None,
        cancel,
    };
    let unpacked = match kind {
        ArchiveKind::Zip => archive::unpack_zip(BufReader::new(file), &to),
        ArchiveKind::TarGz => {
            archive::unpack_tar(flate2::read::GzDecoder::new(BufReader::new(file)), &to)
        }
        ArchiveKind::Tar => archive::unpack_tar(BufReader::new(file), &to),
    };
    unpacked.map(|_| ()).map_err(|refusal| match refusal {
        Refusal::Unreadable(cause) => CoreError::wrap(
            kchess_contracts::said::COULD_NOT_EXTRACT_THE_STOCKFISH_ARCHIVE,
            cause,
        ),
        Refusal::Link => CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_CONTAINS_A_LINK),
        Refusal::UnsafePath | Refusal::Outside => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_HAS_AN_UNSAFE_PATH)
        }
        Refusal::Unsupported => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_CONTAINS_AN_UNSUPPORTED_ENTRY)
        }
        Refusal::TooLarge => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_IS_UNEXPECTEDLY_LARGE)
        }
        Refusal::Cancelled => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_COULD_NOT_BE_EXTRACTED)
        }
        Refusal::Io(cause) => CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_EXTRACT_THE_STOCKFISH_ARCHIVE,
            cause,
        ),
    })
}

/// The executable inside an extracted release: the first `stockfish*` file that is not
/// documentation. Links are not followed.
fn find_binary(root: &Path) -> Result<Option<PathBuf>> {
    let entries = fs::read_dir(root).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_EXTRACTED_STOCKFISH_ARCHIVE,
            cause,
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_THE_EXTRACTED_STOCKFISH_ARCHIVE,
                cause,
            )
        })?;
        let file_type = entry.file_type().map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_THE_EXTRACTED_STOCKFISH_ARCHIVE,
                cause,
            )
        })?;
        let path = entry.path();
        if file_type.is_dir() {
            if let Some(found) = find_binary(&path)? {
                return Ok(Some(found));
            }
        } else if file_type.is_file() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let documentation = [".txt", ".md", ".pdf"]
                .iter()
                .any(|ext| name.ends_with(ext));
            if name.starts_with("stockfish") && !documentation {
                return Ok(Some(path));
            }
        }
    }
    Ok(None)
}

/// Runs the candidate executable through the UCI handshake within the probe deadline. The probe
/// has a registry of its own: the core's refuses new engines while the executable is replaced.
async fn probe_engine(path: &Path) -> Result<()> {
    struct Quiet;
    impl Host for Quiet {
        fn log(&self, _: Level, _: &str, _: &str) {}
        fn emit(&self, _event: CoreEvent) {}
    }
    let hub = EngineHub::new(Arc::new(Quiet));
    let engine = UciController::start(&hub, tokio::process::Command::new(path), PROBE_TIMEOUT)
        .map_err(|_| CoreError::new(COULD_NOT_START))?;
    let ready = engine.ready().await;
    engine.close();
    ready.map_err(|_| CoreError::new(COULD_NOT_START))
}

fn set_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_MAKE_THE_STOCKFISH_EXECUTABLE_RUNNABLE,
                cause,
            )
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

async fn discard(paths: &[PathBuf]) {
    for path in paths {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// The asset of a release for `platform` and `arch`, named as `node_platform` and `node_arch`
/// name them.
pub(crate) fn pick_stockfish_asset<'a>(
    assets: &'a [ReleaseAsset],
    platform: &str,
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    if platform == "darwin" {
        return if arch == "arm64" || arch == "x64" {
            pick_mac_asset(assets, arch)
        } else {
            None
        };
    }
    let os = match platform {
        "win32" => "windows",
        "linux" => "linux",
        _ => "",
    };
    let cpu = match arch {
        "x64" => "x86-64",
        "arm64" => "arm64",
        _ => "",
    };
    if os.is_empty() || cpu.is_empty() {
        return None;
    }
    // Conservative universal builds dispatch at runtime to supported CPU instructions.
    let extension = if platform == "win32" { "zip" } else { "tar.gz" };
    let name = format!("stockfish-{os}-{cpu}-universal.{extension}");
    assets.iter().find(|asset| asset.name == name)
}

/// The macOS build for this CPU; the universal binary runs on both architectures. The first
/// matching asset, in preference order, wins.
pub(crate) fn pick_mac_asset<'a>(
    assets: &'a [ReleaseAsset],
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    let preferred: &[(&str, &str)] = if arch == "arm64" {
        &[
            ("macos", "m1-apple-silicon"),
            ("macos", "apple-silicon"),
            ("macos", "arm64"),
        ]
    } else {
        &[("macos", "x86-64"), ("macos", "x64")]
    };
    preferred
        .iter()
        .chain(std::iter::once(&("macos", "universal")))
        .find_map(|(first, second)| {
            assets
                .iter()
                .find(|asset| matches_in_order(&asset.name, first, second))
        })
}

/// Whether `second` occurs somewhere after `first`, ignoring ASCII case.
fn matches_in_order(name: &str, first: &str, second: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower
        .find(first)
        .is_some_and(|index| lower[index + first.len()..].contains(second))
}
