use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use tokio::process::Command;

use super::managed::{Target, can_download, executable_name, managed_engine};
use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, Result};

pub(crate) const BUNDLED_ENGINE_IDENTITY: &str = "stockfish-native";

#[derive(Clone, Debug)]
pub struct EngineLocations {
    pub managed_dir: PathBuf,
    pub target: Target,
    pub bundled: PathBuf,
    pub variant: PathBuf,
}

pub(crate) use kchess_contracts::types::EngineStatus;

pub async fn engine_status(
    host: &dyn Host,
    locations: &EngineLocations,
    configured: &str,
) -> EngineStatus {
    let managed = managed_engine(host, &locations.managed_dir).await;
    let can_download =
        !kchess_host::app_store() && can_download(locations.target.platform, locations.target.arch);
    if !configured.is_empty() && is_executable_file(host, Path::new(configured)).await {
        return EngineStatus {
            ready: true,
            path: configured.to_string(),
            bundled: false,
            managed,
            can_download,
            identity: None,
        };
    }
    if is_executable_file(host, &locations.bundled).await {
        return EngineStatus {
            ready: true,
            path: String::new(),
            bundled: true,
            managed,
            can_download,
            identity: None,
        };
    }
    host.log(
        Level::Debug,
        "engine",
        &format!(
            "Bundled engine check failed: {} is not executable",
            locations.bundled.display()
        ),
    );
    EngineStatus {
        ready: false,
        path: configured.to_string(),
        bundled: false,
        managed,
        can_download,
        identity: None,
    }
}

pub async fn variant_engine_status(host: &dyn Host, locations: &EngineLocations) -> EngineStatus {
    let ready = is_executable_file(host, &locations.variant).await;
    if !ready {
        host.log(
            Level::Debug,
            "engine",
            &format!(
                "Variant engine check failed: {} is not executable",
                locations.variant.display()
            ),
        );
    }
    EngineStatus {
        ready,
        path: locations.variant.to_string_lossy().into_owned(),
        bundled: false,
        managed: managed_engine(host, &locations.managed_dir).await,
        can_download: false,
        identity: None,
    }
}

async fn is_executable_file(host: &dyn Host, path: &Path) -> bool {
    if !executable(path) {
        return false;
    }
    match tokio::fs::metadata(path).await {
        Ok(metadata) => metadata.is_file(),
        Err(cause) => {
            host.log(
                Level::Debug,
                "engine",
                &format!("Engine executable check failed: {} {cause}", path.display()),
            );
            false
        }
    }
}

pub(crate) fn engine_command(locations: &EngineLocations, status: &EngineStatus) -> Command {
    if status.bundled {
        Command::new(&locations.bundled)
    } else {
        Command::new(&status.path)
    }
}

pub async fn engine_identity(status: &EngineStatus) -> Result<String> {
    if status.bundled {
        return Ok(BUNDLED_ENGINE_IDENTITY.to_string());
    }
    let metadata = tokio::fs::metadata(&status.path).await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_ENGINE_EXECUTABLE,
            cause,
        )
    })?;
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0);
    Ok(format!(
        "{}:{}:{}",
        status.path,
        metadata.len(),
        modified_ms
    ))
}

pub(crate) fn managed_path(managed_dir: &Path) -> PathBuf {
    managed_dir.join(executable_name())
}

pub(crate) fn computer_playing(active: bool, last_move_at: i64, within_ms: i64, now: i64) -> bool {
    active || now.saturating_sub(last_move_at) < within_ms
}

#[derive(Default)]
pub(crate) struct EngineTrust {
    paths: Mutex<HashSet<OsString>>,
}

impl EngineTrust {
    pub(crate) fn trust(&self, path: &Path) {
        self.with_paths(|paths| {
            paths.insert(path.as_os_str().to_os_string());
        });
    }

    pub(crate) fn is_trusted(&self, path: &Path, managed_dir: &Path) -> bool {
        if path.as_os_str() == managed_path(managed_dir).as_os_str() {
            return true;
        }
        self.with_paths(|paths| paths.contains(path.as_os_str()))
    }

    pub(crate) fn clear(&self) {
        self.with_paths(HashSet::clear);
    }

    fn with_paths<T>(&self, action: impl FnOnce(&mut HashSet<OsString>) -> T) -> T {
        let mut paths = crate::tasks::lock(&self.paths);
        action(&mut paths)
    }
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

#[cfg(not(unix))]
fn executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_only_the_managed_engine_and_chosen_paths() {
        let trust = EngineTrust::default();
        let managed = Path::new("/data/engines/stockfish/current");
        assert!(trust.is_trusted(&managed_path(managed), managed));
        assert!(!trust.is_trusted(Path::new("/usr/bin/stockfish"), managed));
        trust.trust(Path::new("/usr/bin/stockfish"));
        assert!(trust.is_trusted(Path::new("/usr/bin/stockfish"), managed));
        trust.clear();
        assert!(!trust.is_trusted(Path::new("/usr/bin/stockfish"), managed));
    }
}
