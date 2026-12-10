//! One live core per profile directory: within this process by a map of claimed profiles, and
//! across processes (a second app launch, the CLI on the same data dir) by an OS lock on a file
//! in the profile.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use kchess_contracts::error::{CoreError, Result};
use kchess_host::config::PROFILE_LOCK;

use crate::tasks::lock;

/// The profiles in use by a live core, by canonical data directory; each holds the claim's token,
/// so a stale release never frees a profile a later core has claimed.
static PROFILES: LazyLock<Mutex<HashMap<PathBuf, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static CLAIMS: AtomicU64 = AtomicU64::new(1);

const DELETE_ALL_DATA: &str = "delete-all-data";

#[derive(Debug, PartialEq, Eq)]
pub enum Erased {
    NotAsked,
    All,
    AllBut(Vec<String>),
}

const IN_USE: kchess_contracts::said::Said =
    kchess_contracts::said::A_KCHESS_CORE_IS_ALREADY_RUNNING_FOR;

#[derive(Debug)]
pub struct ProfileInUse;

impl std::fmt::Display for ProfileInUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("another core holds the profile lock")
    }
}

impl std::error::Error for ProfileInUse {}

fn in_use() -> CoreError {
    CoreError::new(IN_USE).with_cause(ProfileInUse)
}

pub fn is_profile_in_use(error: &CoreError) -> bool {
    std::error::Error::source(error).is_some_and(|cause| cause.is::<ProfileInUse>())
}

/// One core's claim on its profile directory.
pub struct ProfileClaim {
    path: PathBuf,
    token: u64,
    /// The lock file, held open: `release` (or drop) frees the OS advisory lock.
    lock: Mutex<Option<std::fs::File>>,
}

impl ProfileClaim {
    /// Claims the profile at `data_dir` (its real path), or fails when a core already runs there.
    pub fn claim(data_dir: &Path) -> Result<ProfileClaim> {
        let path = std::fs::canonicalize(data_dir).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_OPEN_THE_PROFILE_FOLDER,
                cause,
            )
        })?;
        let token = CLAIMS.fetch_add(1, Ordering::SeqCst);
        let mut profiles = lock(&PROFILES);
        if profiles.contains_key(&path) {
            return Err(in_use());
        }
        // The in-process map cannot see a second process, so the claim also holds an OS
        // advisory lock on a lock file in the data dir for the core's lifetime (`flock` on
        // Unix, `LockFileEx` on Windows: both conflict across open file descriptions, which
        // is exactly how a second process opens the same file).
        let lock = std::fs::File::create(path.join(PROFILE_LOCK)).map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_LOCK_THE_PROFILE, cause)
        })?;
        if let Err(cause) = lock.try_lock() {
            return Err(match cause {
                std::fs::TryLockError::WouldBlock => in_use(),
                std::fs::TryLockError::Error(locked) => {
                    CoreError::caused_by(kchess_contracts::said::COULD_NOT_LOCK_THE_PROFILE, locked)
                }
            });
        }
        profiles.insert(path.clone(), token);
        Ok(ProfileClaim {
            path,
            token,
            lock: Mutex::new(Some(lock)),
        })
    }

    pub fn ask_to_erase(&self) -> Result<()> {
        std::fs::write(self.path.join(DELETE_ALL_DATA), b"").map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_DELETE_KCHESSS_DATA, cause)
        })
    }

    pub fn erase_if_asked(&self, last_try: bool) -> Erased {
        let marker = self.path.join(DELETE_ALL_DATA);
        if !marker.exists() {
            return Erased::NotAsked;
        }
        let erased = self.erase_all_but_the_claim();
        if erased == Erased::All || last_try {
            let _ = std::fs::remove_file(&marker);
        }
        erased
    }

    pub fn erase_keeping_the_mark(&self) -> Erased {
        if !self.path.join(DELETE_ALL_DATA).exists() {
            return Erased::NotAsked;
        }
        self.erase_all_but_the_claim()
    }

    fn erase_all_but_the_claim(&self) -> Erased {
        let mut left = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.path) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == PROFILE_LOCK || name == DELETE_ALL_DATA {
                    continue;
                }
                let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
                let removed = if folder {
                    std::fs::remove_dir_all(entry.path())
                } else {
                    std::fs::remove_file(entry.path())
                };
                if removed.is_err() {
                    left.push(name);
                }
            }
        }
        if left.is_empty() {
            Erased::All
        } else {
            left.sort();
            Erased::AllBut(left)
        }
    }

    /// Frees the profile, once the core has closed it.
    pub fn release(&self) {
        let mut profiles = lock(&PROFILES);
        if profiles.get(&self.path) == Some(&self.token) {
            profiles.remove(&self.path);
        }
        drop(profiles);
        // Free the OS lock now, not at drop: a closed core must be reopenable
        // while its (shut down) object still exists.
        if let Some(file) = lock(&self.lock).take() {
            let _ = file.unlock();
        }
    }
}

impl Drop for ProfileClaim {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erasing_removes_everything_but_the_lock_and_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("kchess-erase-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("logs/old")).unwrap();
        std::fs::write(dir.join("kchess.sqlite"), b"games").unwrap();
        std::fs::write(dir.join("logs/old/app.log"), b"lines").unwrap();
        let claim = ProfileClaim::claim(&dir).unwrap();
        assert_eq!(claim.erase_if_asked(false), Erased::NotAsked);
        assert!(dir.join("kchess.sqlite").exists());
        claim.ask_to_erase().unwrap();
        assert_eq!(claim.erase_if_asked(false), Erased::All);
        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, vec![PROFILE_LOCK.to_string()]);
        assert_eq!(claim.erase_if_asked(false), Erased::NotAsked);
        claim.release();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn erasing_while_running_keeps_the_mark_for_the_close_to_finish() {
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::write(dir.path().join("kchess.db"), b"games").unwrap();
        let claim = ProfileClaim::claim(dir.path()).unwrap();
        assert_eq!(claim.erase_keeping_the_mark(), Erased::NotAsked);
        assert!(dir.path().join("kchess.db").exists());
        claim.ask_to_erase().unwrap();
        assert_eq!(claim.erase_keeping_the_mark(), Erased::All);
        assert!(!dir.path().join("kchess.db").exists());
        std::fs::write(dir.path().join("kchess.db"), b"written before quitting").unwrap();
        assert_eq!(claim.erase_if_asked(false), Erased::All);
        assert!(!dir.path().join("kchess.db").exists());
        assert_eq!(claim.erase_if_asked(false), Erased::NotAsked);
        claim.release();
    }

    /// A claim whose lock a panicking holder poisoned is still released: the profile opens again.
    /// Its release skipped a poisoned lock (`if let Ok(..) = ….lock()`), so the OS lock stayed
    /// held and the profile said a core was running there until the process ended.
    #[test]
    fn a_poisoned_claim_is_still_released() {
        let dir = tempfile::tempdir().expect("a folder");
        let claim = ProfileClaim::claim(dir.path()).expect("the first claim");
        std::thread::scope(|scope| {
            let poisoned = scope.spawn(|| {
                let _held = claim.lock.lock();
                panic!("a holder panics");
            });
            assert!(poisoned.join().is_err());
        });
        assert!(claim.lock.is_poisoned());
        claim.release();
        let again = ProfileClaim::claim(dir.path()).expect("claimed again");
        again.release();
    }
}
