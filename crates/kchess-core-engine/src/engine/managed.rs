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

pub const RELEASE_URL: &str = crate::sources::STOCKFISH.url;
const DOWNLOAD_BASE: &str = crate::sources::STOCKFISH_DOWNLOADS;

pub(crate) use kchess_upstream::stockfish::{PinnedRelease, SHIPPED};

fn download_allowed(release_url: &str, tag: &str, asset: &str, url: &str) -> bool {
    let official =
        release_url == RELEASE_URL || release_url.starts_with(crate::sources::STOCKFISH_TAGS);
    !official || url == format!("{DOWNLOAD_BASE}{tag}/{asset}")
}

pub(crate) fn tag_url(tag: &str) -> String {
    format!("{}{tag}", crate::sources::STOCKFISH_TAGS)
}

pub(crate) const MAX_DOWNLOAD_BYTES: u64 = 300 * 1024 * 1024;
pub(crate) const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;
const RELEASE_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const VERSION_FILE: &str = "VERSION";

const COULD_NOT_START: &str =
    "The downloaded Stockfish could not start. The previous engine was retained.";

pub(crate) fn executable_name() -> &'static str {
    if cfg!(windows) {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

pub fn default_dir(data_dir: &Path, managed_override: Option<&Path>) -> PathBuf {
    managed_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| data_dir.join("engines").join("stockfish").join("current"))
}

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

pub(crate) fn can_download(platform: &str, arch: &str) -> bool {
    ["darwin", "win32", "linux"].contains(&platform) && ["arm64", "x64"].contains(&arch)
}

pub struct ManagedLocation {
    pub dir: PathBuf,
    pub release_url: String,
    pub github_token: Option<String>,
    pub target: Target,
    pub handoff: Option<Arc<dyn EngineHandoff>>,
    pub cancel: CancellationToken,
    pub exit_deadline: Duration,
    pub pinned: Option<&'static PinnedRelease>,
    pub meter: Arc<dyn Meter>,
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

    pub fn shipped(dir: PathBuf) -> ManagedLocation {
        ManagedLocation {
            release_url: tag_url(SHIPPED.tag),
            pinned: Some(&SHIPPED),
            ..ManagedLocation::new(dir)
        }
    }
}

pub trait EngineHandoff: Send + Sync {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>>;
}

pub(crate) type EngineGuard = Box<dyn Send>;

pub(crate) use kchess_contracts::types::EngineManaged as ManagedEngine;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub installed: bool,
    pub path: PathBuf,
    pub version: String,
    pub updated: bool,
}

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

fn dir_lock(dir: &Path) -> Arc<AsyncMutex<()>> {
    static LOCKS: crate::tasks::KeyedLocks<PathBuf> = crate::tasks::KeyedLocks::new();
    LOCKS.of(dir.to_path_buf())
}

pub async fn delete_managed_engine(host: &dyn Host, location: &ManagedLocation) -> Result<()> {
    let result = delete(location).await;
    log_mutation_failure(host, &location.dir, &result);
    result
}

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
                "Could not delete the Stockfish folder.",
                cause,
            )),
        }
    })
    .await
    .map_err(|cause| {
        CoreError::new(
            "Could not delete the Stockfish folder: the deletion stopped partway. Try again.",
        )
        .with_cause(cause)
    })?
}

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

async fn install(
    host: &dyn Host,
    location: &ManagedLocation,
    held: tokio::sync::OwnedMutexGuard<()>,
) -> Result<InstallResult> {
    if kchess_host::app_store() {
        return Err(CoreError::new(
            "The App Store version uses the Stockfish it comes with.",
        ));
    }
    let dir = location.dir.clone();
    let cancel = &location.cancel;
    let client = download::client(host, None).map_err(|cause| {
        CoreError::new(
            "Could not start the Stockfish download: KChess could not set up a connection. \
                 Restart KChess, then try again.",
        )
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
        .map_err(|cause| CoreError::caused_by("Could not create a staging folder.", cause))?;
    let archive = staging.path().join(&download.name);
    let (digest, received) =
        download_archive(&*location.meter, &client, &download.url, &archive, cancel).await?;
    if received as f64 != download.size {
        return Err(CoreError::new("Stockfish download was incomplete."));
    }
    if digest != download.sha256 {
        return Err(CoreError::new(
            "Stockfish download failed its SHA-256 check.",
        ));
    }
    let kind = archive_kind(&download.name)
        .ok_or_else(|| CoreError::new("Unsupported Stockfish archive."))?;

    let extracted = staging.path().join("extracted");
    let source = extract_engine(kind, archive, extracted).await?;

    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|cause| CoreError::caused_by("Could not create the Stockfish folder.", cause))?;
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
                CoreError::caused_by("Could not stage the Stockfish executable.", cause)
            })?;
        set_executable(&pending)?;
        probe_engine(&pending).await?;
        tokio::fs::write(&pending_version, &version_text)
            .await
            .map_err(|cause| CoreError::caused_by("Could not stage the Stockfish version.", cause))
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

struct Download {
    name: String,
    url: String,
    size: f64,
    sha256: String,
}

fn choose_download(location: &ManagedLocation, release: &Release) -> Result<Download> {
    let pin = match location.pinned {
        Some(pinned) => {
            if release.tag != pinned.tag {
                return Err(CoreError::new(format!(
                    "GitHub answered Stockfish {} for the pinned {}.",
                    release.tag, pinned.tag
                )));
            }
            let entry = pinned
                .assets
                .iter()
                .find(|(platform, arch, _, _)| {
                    *platform == location.target.platform && *arch == location.target.arch
                })
                .ok_or_else(|| CoreError::new("No pinned Stockfish download for this platform."))?;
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
    .ok_or_else(|| CoreError::new("No compatible official Stockfish download was found."))?
    .clone();
    let (Some(url), Some(size)) = (asset.browser_download_url.clone(), asset.size) else {
        return Err(CoreError::new("Invalid Stockfish download metadata."));
    };
    if !size.is_finite() || !is_plain_file_name(&asset.name) {
        return Err(CoreError::new("Invalid Stockfish download metadata."));
    }
    if !download_allowed(&location.release_url, &release.tag, &asset.name, &url) {
        return Err(CoreError::new(
            "The Stockfish download is not from the official release.",
        ));
    }
    let digest = match pin {
        Some((_, digest)) => digest.to_string(),
        None => expected_digest(asset.digest.as_deref()).ok_or_else(|| {
            CoreError::new("The Stockfish release has no SHA-256 digest, so it cannot be verified.")
        })?,
    };
    if size > MAX_DOWNLOAD_BYTES as f64 {
        return Err(DOWNLOAD_WORDING.too_large());
    }
    Ok(Download {
        name: asset.name,
        url,
        size,
        sha256: digest,
    })
}

async fn publish(
    location: &ManagedLocation,
    held: tokio::sync::OwnedMutexGuard<()>,
    pending: PathBuf,
    pending_version: PathBuf,
    path: &Path,
) -> Result<()> {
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
                CoreError::caused_by("Could not replace the Stockfish executable.", cause)
            })?;
            std::fs::rename(&pending_version, &version_path).map_err(|cause| {
                CoreError::caused_by("Could not record the Stockfish version.", cause)
            })
        })
    };
    let committed = renamed
        .await
        .map_err(|cause| {
            CoreError::new(
                "Could not replace the Stockfish executable: the update stopped partway. Your \
                 current Stockfish is kept; try again.",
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

struct Release {
    tag: String,
    assets: Vec<ReleaseAsset>,
}

const RELEASE_WORDING: download::Wording = download::Wording {
    what: "the list of Stockfish releases",
    from: "GitHub",
};

const DOWNLOAD_WORDING: download::Wording = download::Wording {
    what: "Stockfish",
    from: "GitHub",
};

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
        .map_err(|_| CoreError::new("Invalid Stockfish release metadata."))?;
    let tag = value.get("tag_name").and_then(Value::as_str);
    let assets = value.get("assets").and_then(Value::as_array);
    let (Some(tag), Some(assets)) = (tag, assets) else {
        return Err(CoreError::new("Invalid Stockfish release metadata."));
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
    let mut file = tokio::fs::File::create(archive)
        .await
        .map_err(|cause| CoreError::caused_by("Could not stage the Stockfish download.", cause))?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = body.next().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|cause| {
            CoreError::caused_by("Could not stage the Stockfish download.", cause)
        })?;
    }
    file.flush()
        .await
        .map_err(|cause| CoreError::caused_by("Could not stage the Stockfish download.", cause))?;
    Ok((hex(&hasher.finalize()), body.received()))
}

fn expected_digest(digest: Option<&str>) -> Option<String> {
    let lower = digest?.to_ascii_lowercase();
    let hex = lower.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_string())
}

fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    TarGz,
    Tar,
}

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
    let failed = || CoreError::new("Stockfish archive could not be extracted.");
    let found = match tokio::time::timeout(EXTRACT_TIMEOUT, &mut work).await {
        Ok(joined) => joined.map_err(|_| failed())??,
        Err(_) => {
            stop.cancel();
            let _ = work.await;
            return Err(failed());
        }
    };
    found.ok_or_else(|| CoreError::new("Stockfish executable was missing from the release."))
}

fn extract(
    kind: ArchiveKind,
    archive: &Path,
    root: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    fs::create_dir_all(root)
        .map_err(|cause| CoreError::caused_by("Could not extract the Stockfish archive.", cause))?;
    let file = fs::File::open(archive)
        .map_err(|cause| CoreError::caused_by("Could not read the Stockfish archive.", cause))?;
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
        Refusal::Unreadable(cause) => {
            CoreError::wrap("Could not extract the Stockfish archive.", cause)
        }
        Refusal::Link => CoreError::new("Stockfish archive contains a link."),
        Refusal::UnsafePath | Refusal::Outside => {
            CoreError::new("Stockfish archive has an unsafe path.")
        }
        Refusal::Unsupported => CoreError::new("Stockfish archive contains an unsupported entry."),
        Refusal::TooLarge => CoreError::new("Stockfish archive is unexpectedly large."),
        Refusal::Cancelled => CoreError::new("Stockfish archive could not be extracted."),
        Refusal::Io(cause) => {
            CoreError::caused_by("Could not extract the Stockfish archive.", cause)
        }
    })
}

fn find_binary(root: &Path) -> Result<Option<PathBuf>> {
    let entries = fs::read_dir(root).map_err(|cause| {
        CoreError::caused_by("Could not read the extracted Stockfish archive.", cause)
    })?;
    for entry in entries {
        let entry = entry.map_err(|cause| {
            CoreError::caused_by("Could not read the extracted Stockfish archive.", cause)
        })?;
        let file_type = entry.file_type().map_err(|cause| {
            CoreError::caused_by("Could not read the extracted Stockfish archive.", cause)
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
            CoreError::caused_by("Could not make the Stockfish executable runnable.", cause)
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
    let extension = if platform == "win32" { "zip" } else { "tar.gz" };
    let name = format!("stockfish-{os}-{cpu}-universal.{extension}");
    assets.iter().find(|asset| asset.name == name)
}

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

fn matches_in_order(name: &str, first: &str, second: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower
        .find(first)
        .is_some_and(|index| lower[index + first.len()..].contains(second))
}
