//! One live core per profile directory: within this process by a map of claimed profiles, and
//! across processes (a second app launch, the CLI on the same data dir) by an OS lock on a file
//! in the profile.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use kchess_contracts::error::{CoreError, Result};

use crate::tasks::lock;

/// The profiles in use by a live core, by canonical data directory; each holds the claim's token,
/// so a stale release never frees a profile a later core has claimed.
static PROFILES: LazyLock<Mutex<HashMap<PathBuf, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static CLAIMS: AtomicU64 = AtomicU64::new(1);

/// The lock file a live core holds in its profile directory.
const PROFILE_LOCK: &str = "profile.lock";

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
        let path = std::fs::canonicalize(data_dir)
            .map_err(|cause| CoreError::caused_by("Could not open the profile folder.", cause))?;
        let token = CLAIMS.fetch_add(1, Ordering::SeqCst);
        let mut profiles = lock(&PROFILES);
        if profiles.contains_key(&path) {
            return Err(CoreError::new(
                "A KChess core is already running for this profile.",
            ));
        }
        // The in-process map cannot see a second process, so the claim also holds an OS
        // advisory lock on a lock file in the data dir for the core's lifetime (`flock` on
        // Unix, `LockFileEx` on Windows: both conflict across open file descriptions, which
        // is exactly how a second process opens the same file).
        let lock = std::fs::File::create(path.join(PROFILE_LOCK))
            .map_err(|cause| CoreError::caused_by("Could not lock the profile.", cause))?;
        if let Err(cause) = lock.try_lock() {
            return Err(match cause {
                std::fs::TryLockError::WouldBlock => {
                    CoreError::new("A KChess core is already running for this profile.")
                }
                std::fs::TryLockError::Error(locked) => {
                    CoreError::caused_by("Could not lock the profile.", locked)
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
