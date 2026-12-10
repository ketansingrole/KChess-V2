//! The offline voice model that voice input loads. The model is downloaded once, verified against its published
//! SHA-256, unpacked as the `model` folder in the profile's voice folder, and recorded with a
//! marker (`model.json`) listing every file's size and SHA-256. A cache is trusted only while the
//! marker and the files still match; a damaged cache is replaced by the next `ensure`. The
//! recognizer (`recognizer.rs`) reads the folder. A verified `model.tar.gz` from an earlier
//! release is unpacked into the folder instead of downloading the model again.
//!
//! Concurrent `ensure` calls share one preparation, which runs on its own task, so dropping a
//! caller does not abandon the download. Preparation happens in a `.prepare-*` folder inside the
//! voice folder that is removed on every outcome; only a fully prepared archive is published.

use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use kchess_contracts::CoreEvent;
use kchess_contracts::types::{ProfileArea, ProfileChange, UsageKind};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

pub mod recognizer;

use crate::archive::{self, Refusal};
use crate::download;
use crate::host::{Host, Level};
use crate::usage::Meter;
use kchess_contracts::error::{CoreError, Result};

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const PREPARE_TIMEOUT: Duration = Duration::from_secs(120);
/// Larger downloads are refused, both from the response header and while streaming.
#[doc(hidden)]
pub const MAX_DOWNLOAD_BYTES: u64 = 50 * 1024 * 1024;
/// Total uncompressed size the archive may expand to.
pub(crate) const MAX_EXTRACTED_BYTES: u64 = 200 * 1024 * 1024;
const MODEL_FOLDER: &str = "model";
const MARKER_FILE: &str = "model.json";
/// What earlier releases published (a repacked archive for the browser recognizer), removed by
/// the next preparation.
const LEGACY_FILES: [&str; 2] = ["model.tar.gz", "model.tar.gz.json"];
const LEGACY_ARCHIVE: &str = LEGACY_FILES[0];
const LEGACY_MARKER: &str = LEGACY_FILES[1];
const CHECKSUM_MESSAGE: kchess_contracts::said::Said =
    kchess_contracts::said::VOICE_MODEL_CHECKSUM_MISMATCH_TRY_DOWNLOADING_IT;
const INVALID_MESSAGE: kchess_contracts::said::Said =
    kchess_contracts::said::INVALID_VOICE_MODEL_ARCHIVE;
const STOPPED_MESSAGE: kchess_contracts::said::Said =
    kchess_contracts::said::VOICE_MODEL_PREPARATION_STOPPED_UNEXPECTEDLY;
const CLOSING_MESSAGE: kchess_contracts::said::Said =
    kchess_contracts::said::VOICE_INPUT_IS_CLOSING;
const REPLACE: kchess_contracts::said::Said =
    kchess_contracts::said::COULD_NOT_REPLACE_THE_VOICE_MODEL;
const REMOVED_MESSAGE: kchess_contracts::said::Said =
    kchess_contracts::said::THE_VOICE_MODEL_WAS_DELETED;
const STILL_PREPARING: kchess_contracts::said::Said =
    kchess_contracts::said::THE_VOICE_MODEL_IS_STILL_DOWNLOADING;

/// The model KChess ships a download for: its archive's folder name and the SHA-256 of the zip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceModel {
    pub name: String,
    pub url: String,
    pub sha256: String,
}

impl VoiceModel {
    /// The Vosk English model.
    pub(crate) fn official() -> VoiceModel {
        VoiceModel {
            name: "vosk-model-small-en-us-0.15".into(),
            url: crate::sources::VOSK_MODEL.url.into(),
            sha256: "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498".into(),
        }
    }
}

/// The archive and model this core prepares: the official download, or the test switches' model.
pub fn active_model(test: Option<&crate::host::TestVoiceModel>) -> (Archive, VoiceModel) {
    if let Some(test) = test {
        let model = VoiceModel {
            name: test.name.clone(),
            url: test.archive.to_string_lossy().into_owned(),
            sha256: test.sha256.clone(),
        };
        return (Archive::File(test.archive.clone()), model);
    }
    let model = VoiceModel::official();
    (Archive::Url(model.url.clone()), model)
}

/// Where the zip comes from: the model's URL, or a local file (a test fixture, so the tests need
/// no network).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Archive {
    Url(String),
    File(PathBuf),
}

#[doc(hidden)]
pub use kchess_contracts::voice::{Phase, Progress, Status};

/// The voice folder of the profile whose data directory is `data_dir`, which the model cache
/// prepares the model in.
pub fn cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("voice")
}

/// The model folder of the profile whose data directory is `data_dir`.
pub fn model_dir(data_dir: &Path) -> PathBuf {
    cache_dir(data_dir).join(MODEL_FOLDER)
}

/// One file of the published folder.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MarkerFile {
    /// Its path inside the folder, `/`-separated.
    path: String,
    size: u64,
    sha256: String,
}

/// The marker written beside a published model (`model.json`).
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Marker {
    /// The SHA-256 of the downloaded zip the model was prepared from.
    source: String,
    files: Vec<MarkerFile>,
}

impl Marker {
    fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// The marker an earlier release wrote beside its repacked `model.tar.gz`.
#[derive(Deserialize)]
struct LegacyMarker {
    /// The SHA-256 of the downloaded zip the archive was prepared from.
    source: String,
    /// The SHA-256 of `model.tar.gz`.
    sha256: String,
    size: u64,
}

type Pending = Shared<BoxFuture<'static, Result<PathBuf>>>;

#[derive(Default)]
struct State {
    pending: Option<Pending>,
    progress: Option<Progress>,
}

struct Inner {
    host: Arc<dyn Host>,
    meter: Arc<dyn Meter>,
    directory: PathBuf,
    archive: Archive,
    model: VoiceModel,
    state: Mutex<State>,
    /// Cancelled when the core closes: a running preparation stops and no new one starts.
    closing: CancellationToken,
}

/// One verified, persistent model per profile. Concurrent `ensure` calls share preparation.
#[derive(Clone)]
pub struct VoiceModelCache {
    inner: Arc<Inner>,
}

impl VoiceModelCache {
    pub fn new(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        directory: PathBuf,
        archive: Archive,
        model: VoiceModel,
    ) -> VoiceModelCache {
        VoiceModelCache {
            inner: Arc::new(Inner {
                host,
                meter,
                directory,
                archive,
                model,
                state: Mutex::new(State::default()),
                closing: CancellationToken::new(),
            }),
        }
    }

    /// The published model folder (`model` in the voice folder).
    #[doc(hidden)]
    pub fn path(&self) -> PathBuf {
        self.inner.directory.join(MODEL_FOLDER)
    }

    fn marker_path(&self) -> PathBuf {
        self.inner.directory.join(MARKER_FILE)
    }

    /// Whether a verified model is installed, and whether a preparation is running.
    pub async fn status(&self) -> Status {
        if let Some(progress) = self.busy() {
            return busy(progress);
        }
        let bytes = match self.cached().await {
            Some(bytes) => bytes,
            // An earlier release's archive is unpacked by the next `ensure` without a download.
            None => self.legacy().await.map_or(0, |(_, size)| size),
        };
        // Preparation may start while the cache checksums are being checked.
        if let Some(progress) = self.busy() {
            return busy(progress);
        }
        Status {
            installed: bytes > 0,
            bytes,
            busy: false,
            progress: None,
        }
    }

    /// The path of the verified model, preparing it first when needed. Concurrent callers share
    /// one preparation, whose progress every client hears once (`voicemodel:progress`).
    pub async fn ensure(&self) -> Result<PathBuf> {
        let pending = {
            let mut state = self.lock();
            if state.pending.is_none() && !self.inner.closing.is_cancelled() {
                state.pending = Some(self.spawn_preparation());
            }
            state.pending.clone()
        };
        match pending {
            Some(pending) => pending.await,
            None => Err(CoreError::new(CLOSING_MESSAGE)),
        }
    }

    fn spawn_preparation(&self) -> Pending {
        let cache = self.clone();
        let task = crate::tasks::spawn(async move {
            let outcome = cache.prepare().await;
            cache.finish();
            outcome
        });
        async move {
            match task.await {
                Ok(Ok(path)) => Ok(path),
                Ok(Err(error)) => Err(error),
                Err(_) => Err(CoreError::new(STOPPED_MESSAGE)),
            }
        }
        .boxed()
        .shared()
    }

    /// Stops a running preparation and waits for it to end, its staging folder removed, and
    /// starts no other. The core calls it before releasing the profile: a preparation that
    /// outlived it once went on writing the voice folder while another process opened the
    /// profile and prepared the model too.
    pub async fn shutdown(&self) {
        self.inner.closing.cancel();
        let pending = self.lock().pending.clone();
        if let Some(pending) = pending {
            let _ = pending.await;
        }
    }

    /// Removes the installed model, and an earlier release's archive, so its space comes back;
    /// the next `ensure` downloads it again. Refused while a preparation runs. The removal holds
    /// the preparation's place, so an `ensure` meanwhile fails rather than publishing into a
    /// folder being removed.
    pub async fn delete(&self) -> Result<()> {
        let removal = {
            let mut state = self.lock();
            if state.pending.is_some() {
                return Err(CoreError::new(STILL_PREPARING));
            }
            if self.inner.closing.is_cancelled() {
                return Err(CoreError::new(CLOSING_MESSAGE));
            }
            let cache = self.clone();
            let task = crate::tasks::spawn(async move {
                let outcome = cache.remove().await;
                cache.finish();
                outcome
            });
            let removal = async move {
                match task.await {
                    Ok(outcome) => outcome,
                    Err(_) => Err(CoreError::new(STOPPED_MESSAGE)),
                }
            }
            .boxed()
            .shared();
            let joined = removal.clone();
            state.pending = Some(
                async move {
                    Err(match joined.await {
                        Ok(()) => CoreError::new(REMOVED_MESSAGE),
                        Err(error) => error,
                    })
                }
                .boxed()
                .shared(),
            );
            removal
        };
        removal.await
    }

    /// The marker goes first, so a removal cut short reads as not installed.
    async fn remove(&self) -> Result<()> {
        const WHY: kchess_contracts::said::Said =
            kchess_contracts::said::COULD_NOT_DELETE_THE_VOICE_MODEL;
        remove_if_present(&self.marker_path(), WHY).await?;
        for legacy in LEGACY_FILES {
            remove_if_present(&self.inner.directory.join(legacy), WHY).await?;
        }
        remove_dir_if_present(&self.path(), WHY).await
    }

    /// Forget the finished preparation so the next `status` or `ensure` starts from scratch.
    fn finish(&self) {
        {
            let mut state = self.lock();
            state.pending = None;
            state.progress = None;
        }
        self.inner
            .host
            .emit(CoreEvent::ProfileChanged(ProfileChange {
                areas: vec![ProfileArea::VoiceModel],
                origin: crate::connection::NOBODY,
            }));
    }

    /// `Some(progress)` while a preparation runs (the progress may not have been reported yet).
    fn busy(&self) -> Option<Option<Progress>> {
        let state = self.lock();
        state.pending.is_some().then(|| state.progress.clone())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        crate::tasks::lock(&self.inner.state)
    }

    fn report(&self, progress: Progress) {
        self.lock().progress = Some(progress.clone());
        self.inner
            .host
            .emit(CoreEvent::VoiceModelProgress(progress));
    }

    fn debug(&self, message: &str) {
        self.inner.host.log(Level::Debug, "voice", message);
    }

    /// The installed model's size while the published folder still matches its marker: every
    /// listed file present with its size and checksum. A failure to read them is logged and counts
    /// as not installed; a mismatch is simply not installed.
    async fn cached(&self) -> Option<u64> {
        match self.check().await {
            Ok(bytes) => bytes,
            Err(cause) => {
                self.debug(&format!("Voice model cache check failed: {cause:#}"));
                None
            }
        }
    }

    async fn check(&self) -> Result<Option<u64>> {
        let text = tokio::fs::read_to_string(self.marker_path())
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CHECK_THE_VOICE_MODEL,
                    cause,
                )
            })?;
        let marker: Marker = serde_json::from_str(&text).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_CHECK_THE_VOICE_MODEL,
                cause,
            )
        })?;
        if marker.source != self.inner.model.sha256 || marker.files.is_empty() {
            return Ok(None);
        }
        let folder = self.path();
        let verified = tokio::task::spawn_blocking(move || verify(&folder, &marker))
            .await
            .map_err(|_| CoreError::new(STOPPED_MESSAGE))??;
        Ok(verified)
    }

    /// The path and size of an earlier release's `model.tar.gz` while it still matches its marker
    /// and was prepared from the current model. Anything else is not a usable archive.
    async fn legacy(&self) -> Option<(PathBuf, u64)> {
        let legacy = self.inner.directory.join(LEGACY_ARCHIVE);
        let text = tokio::fs::read_to_string(self.inner.directory.join(LEGACY_MARKER))
            .await
            .ok()?;
        let marker: LegacyMarker = serde_json::from_str(&text).ok()?;
        if marker.source != self.inner.model.sha256 || marker.size == 0 {
            return None;
        }
        let length = tokio::fs::metadata(&legacy).await.ok()?.len();
        if length != marker.size {
            return None;
        }
        let path = legacy.clone();
        let digest = tokio::task::spawn_blocking(move || kchess_delta::file_digest(&path))
            .await
            .ok()?
            .ok()?;
        (digest == marker.sha256).then_some((legacy, marker.size))
    }

    async fn prepare(&self) -> Result<PathBuf> {
        self.report(Progress {
            phase: Phase::Checking,
            received: 0,
            total: None,
        });
        if self.cached().await.is_some() {
            return Ok(self.path());
        }
        let directory = self.inner.directory.clone();
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CREATE_THE_VOICE_FOLDER,
                    cause,
                )
            })?;
        let staging = tempfile::Builder::new()
            .prefix(".prepare-")
            .tempdir_in(&directory)
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CREATE_A_STAGING_FOLDER,
                    cause,
                )
            })?;
        match self.stage(staging.path()).await {
            Ok(()) => Ok(self.path()),
            Err(cause) => {
                let error = CoreError::new(kchess_contracts::said::voice_input_isnt_ready(
                    cause.message.to_string(),
                ));
                // The person reads the step that failed; the log keeps why it failed.
                Err(match &cause.detail {
                    Some(detail) => error.with_detail(detail),
                    None => error,
                })
            }
        }
    }

    /// Obtain, verify, prepare and publish the model through `staging`. Only a fully prepared
    /// folder reaches the voice folder; a missing marker makes an interrupted install retry.
    async fn stage(&self, staging: &Path) -> Result<()> {
        let marker = match self.migrate(staging).await {
            Some(marker) => marker,
            None => {
                self.report(Progress {
                    phase: Phase::Downloading,
                    received: 0,
                    total: None,
                });
                let zip = staging.join("model.zip");
                let received = self.fetch(&zip).await?;
                self.report(Progress {
                    phase: Phase::Preparing,
                    received,
                    total: None,
                });
                self.prepare_archive(&zip, staging).await?
            }
        };
        // Once the core closes, the voice folder is left as it is.
        if self.inner.closing.is_cancelled() {
            return Err(CoreError::new(CLOSING_MESSAGE));
        }
        let prepared = staging.join("unpacked").join(&self.inner.model.name);
        let path = self.path();
        let marker_file = self.marker_path();
        remove_if_present(&marker_file, REPLACE).await?;
        for legacy in LEGACY_FILES {
            remove_if_present(&self.inner.directory.join(legacy), REPLACE).await?;
        }
        remove_dir_if_present(&path, REPLACE).await?;
        tokio::fs::rename(&prepared, &path).await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_PUBLISH_THE_VOICE_MODEL,
                cause,
            )
        })?;
        let ready = staging.join("ready.json");
        let text = serde_json::to_vec(&marker).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_RECORD_THE_VOICE_MODEL,
                cause,
            )
        })?;
        tokio::fs::write(&ready, text).await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_RECORD_THE_VOICE_MODEL,
                cause,
            )
        })?;
        tokio::fs::rename(&ready, &marker_file)
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_RECORD_THE_VOICE_MODEL,
                    cause,
                )
            })
    }

    /// Unpack an earlier release's verified `model.tar.gz` into `staging/unpacked`, so upgrading
    /// keeps the model without a download. `None` when there is none or it cannot be unpacked;
    /// the caller then downloads the model, and publishing removes the legacy files.
    async fn migrate(&self, staging: &Path) -> Option<Marker> {
        let (legacy, size) = self.legacy().await?;
        self.report(Progress {
            phase: Phase::Preparing,
            received: size,
            total: None,
        });
        let staging = staging.to_path_buf();
        let model = self.inner.model.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let built = unpack_legacy(&legacy, &staging, &model);
            if built.is_err() {
                let _ = fs::remove_dir_all(staging.join("unpacked"));
            }
            built
        })
        .await;
        match outcome {
            Ok(Ok(marker)) => Some(marker),
            Ok(Err(error)) => {
                self.inner.host.log(
                    Level::Warn,
                    "voice",
                    &format!("Earlier voice model could not be reused: {error:#}"),
                );
                None
            }
            Err(_) => None,
        }
    }

    /// Put the zip into `zip`, returning the bytes kept.
    async fn fetch(&self, zip: &Path) -> Result<u64> {
        match &self.inner.archive {
            Archive::File(source) => {
                let length = tokio::fs::metadata(source)
                    .await
                    .map_err(|cause| {
                        CoreError::caused_by(
                            kchess_contracts::said::VOICE_MODEL_IS_UNAVAILABLE,
                            cause,
                        )
                    })?
                    .len();
                if length > MAX_DOWNLOAD_BYTES {
                    return Err(WORDING.too_large());
                }
                tokio::fs::copy(source, zip).await.map_err(|cause| {
                    CoreError::caused_by(
                        kchess_contracts::said::COULD_NOT_STAGE_THE_VOICE_MODEL,
                        cause,
                    )
                })?;
                self.report(Progress {
                    phase: Phase::Downloading,
                    received: length,
                    total: Some(length),
                });
                Ok(length)
            }
            Archive::Url(url) => self.download(url, zip).await,
        }
    }

    /// Downloads the zip. The preparation has no caller to cancel it (callers share it and may
    /// leave), so only its deadline and the core closing end it.
    async fn download(&self, url: &str, zip: &Path) -> Result<u64> {
        let client = download::client(&*self.inner.host, None)?;
        let limits = download::Limits {
            max_bytes: MAX_DOWNLOAD_BYTES,
            deadline: Some(tokio::time::Instant::now() + DOWNLOAD_TIMEOUT),
        };
        let closing = &self.inner.closing;
        let usage = download::Usage {
            meter: &*self.inner.meter,
            kind: UsageKind::Other,
        };
        let mut body = download::open(
            &client,
            || client.get(url),
            limits,
            closing,
            usage,
            &WORDING,
        )
        .await?;
        let mut file = tokio::fs::File::create(zip).await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_STAGE_THE_VOICE_MODEL,
                cause,
            )
        })?;
        loop {
            let chunk = tokio::select! {
                chunk = body.next() => chunk?,
                () = closing.cancelled() => return Err(CoreError::new(CLOSING_MESSAGE)),
            };
            let Some(chunk) = chunk else { break };
            file.write_all(&chunk).await.map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_STAGE_THE_VOICE_MODEL,
                    cause,
                )
            })?;
            self.report(Progress {
                phase: Phase::Downloading,
                received: body.received(),
                total: body.total(),
            });
        }
        file.flush().await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_STAGE_THE_VOICE_MODEL,
                cause,
            )
        })?;
        Ok(body.received())
    }

    /// Verify and unpack the zip on a blocking thread. On timeout the work is told to stop at its
    /// next member and awaited, so the staging folder is only removed once nothing writes to it.
    async fn prepare_archive(&self, zip: &Path, staging: &Path) -> Result<Marker> {
        let cancel = CancellationToken::new();
        let (zip_path, staging_path) = (zip.to_path_buf(), staging.to_path_buf());
        let model = self.inner.model.clone();
        let flag = cancel.clone();
        let mut work =
            tokio::task::spawn_blocking(move || build(&zip_path, &staging_path, &model, &flag));
        let outcome = tokio::select! {
            joined = tokio::time::timeout(PREPARE_TIMEOUT, &mut work) => match joined {
                Ok(joined) => joined.map_err(|_| CoreError::new(STOPPED_MESSAGE))?,
                Err(_) => {
                    cancel.cancel();
                    let _ = work.await;
                    Err(CoreError::new(kchess_contracts::said::VOICE_MODEL_PREPARATION_TIMED_OUT))
                }
            },
            () = self.inner.closing.cancelled() => {
                cancel.cancel();
                let _ = work.await;
                return Err(CoreError::new(CLOSING_MESSAGE));
            }
        };
        if let Err(error) = &outcome {
            self.inner.host.log(
                Level::Warn,
                "voice",
                &format!("Voice model preparation failed: {error:#}"),
            );
        }
        outcome
    }
}

fn busy(progress: Option<Progress>) -> Status {
    Status {
        installed: false,
        bytes: 0,
        busy: true,
        progress,
    }
}

/// Removes the file at `path` when it is there; `why` names a failure.
async fn remove_if_present(path: &Path, why: kchess_contracts::said::Said) -> Result<()> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(cause) => Err(CoreError::caused_by(why, cause)),
    }
}

/// Removes the folder at `path` when it is there; `why` names a failure.
async fn remove_dir_if_present(path: &Path, why: kchess_contracts::said::Said) -> Result<()> {
    match tokio::fs::remove_dir_all(path).await {
        Ok(()) => Ok(()),
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(cause) => Err(CoreError::caused_by(why, cause)),
    }
}

/// The total size of the files `marker` lists under `folder` when each still has its size and
/// checksum; `None` on the first that does not.
fn verify(folder: &Path, marker: &Marker) -> Result<Option<u64>> {
    for file in &marker.files {
        let Some(relative) = archive::safe_relative(&file.path) else {
            return Ok(None);
        };
        let path = folder.join(relative);
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() == file.size => {}
            Ok(_) => return Ok(None),
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(cause) => {
                return Err(CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CHECK_THE_VOICE_MODEL,
                    cause,
                ));
            }
        }
        let digest = kchess_delta::file_digest(&path).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_CHECK_THE_VOICE_MODEL,
                cause,
            )
        })?;
        if digest != file.sha256 {
            return Ok(None);
        }
    }
    Ok(Some(marker.bytes()))
}

/// Every file under `folder` with its size and SHA-256, sorted by path.
fn describe(folder: &Path) -> io::Result<Vec<MarkerFile>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<MarkerFile>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(MarkerFile {
                    path: relative,
                    size: entry.metadata()?.len(),
                    sha256: kchess_delta::file_digest(&path)?,
                });
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(folder, folder, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// How the model download words its failures.
static WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::THE_VOICE_MODEL,
    from: kchess_contracts::said::ALPHA_CEPHEI,
};

/// The blocking half of preparation: check the zip's digest, unpack it under the model's folder
/// name in `staging/unpacked`, and describe every file of the result.
fn build(
    zip: &Path,
    staging: &Path,
    model: &VoiceModel,
    cancel: &CancellationToken,
) -> Result<Marker> {
    let digest = kchess_delta::file_digest(zip).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_VOICE_MODEL_ARCHIVE,
            cause,
        )
    })?;
    if digest != model.sha256 {
        return Err(CoreError::new(CHECKSUM_MESSAGE));
    }
    let extracted = staging.join("unpacked");
    extract(zip, &extracted, &model.name, cancel)?;
    let files = describe(&extracted.join(&model.name)).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_RECORD_THE_VOICE_MODEL,
            cause,
        )
    })?;
    Ok(Marker {
        source: model.sha256.clone(),
        files,
    })
}

/// The blocking half of a migration: unpack the files under `name/` of an earlier release's
/// `model.tar.gz` into `staging/unpacked` and describe them.
fn unpack_legacy(archive: &Path, staging: &Path, model: &VoiceModel) -> Result<Marker> {
    let extracted = staging.join("unpacked");
    let reader = |file| flate2::read::GzDecoder::new(BufReader::new(file));
    unpack(archive, &extracted, &model.name, None, |file, to| {
        archive::unpack_tar(reader(file), to)
    })?;
    let files = describe(&extracted.join(&model.name)).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_RECORD_THE_VOICE_MODEL,
            cause,
        )
    })?;
    Ok(Marker {
        source: model.sha256.clone(),
        files,
    })
}

/// Unpack the zip's files under `name/` into `root`.
fn extract(zip: &Path, root: &Path, name: &str, cancel: &CancellationToken) -> Result<()> {
    unpack(zip, root, name, Some(cancel), |file, to| {
        archive::unpack_zip(BufReader::new(file), to)
    })
}

/// Unpack `source` with `unpack` into `root`. Every file must be inside `name/`; links, unsafe
/// paths and archives that expand beyond the budget fail with the invalid-archive message.
fn unpack(
    source: &Path,
    root: &Path,
    name: &str,
    cancel: Option<&CancellationToken>,
    unpack: impl FnOnce(File, &archive::Unpack) -> std::result::Result<usize, Refusal>,
) -> Result<()> {
    fs::create_dir_all(root).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_UNPACK_THE_VOICE_MODEL,
            cause,
        )
    })?;
    let file = File::open(source).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_VOICE_MODEL_ARCHIVE,
            cause,
        )
    })?;
    let folder = format!("{name}/");
    let to = archive::Unpack {
        root,
        budget: MAX_EXTRACTED_BYTES,
        prefix: Some(&folder),
        cancel,
    };
    match unpack(file, &to) {
        Ok(0) => Err(CoreError::new(
            kchess_contracts::said::VOICE_MODEL_ARCHIVE_IS_EMPTY,
        )),
        Ok(_) => Ok(()),
        Err(Refusal::Cancelled) => Err(CoreError::aborted(
            kchess_contracts::said::VOICE_MODEL_PREPARATION_WAS_CANCELLED,
        )),
        Err(Refusal::Io(cause)) => Err(CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_UNPACK_THE_VOICE_MODEL,
            cause,
        )),
        Err(_) => Err(CoreError::new(INVALID_MESSAGE)),
    }
}
