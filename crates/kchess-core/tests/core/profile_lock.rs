use std::fs::File;
use std::sync::Arc;

use kchess_core::profile_lock::{ProfileClaim, is_profile_in_use};
use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;

const LOCK: &str = "profile.lock";
const RUNNING: &str = "A KChess core is already running for this profile.";

fn hold_as_another_process(lock: &std::path::Path) -> File {
    let file = File::create(lock).expect("lock file");
    file.try_lock().expect("holder locks");
    file
}

#[test]
fn a_lock_held_elsewhere_refuses_the_claim() {
    let dir = tempfile::tempdir().expect("profile");
    let _holder = hold_as_another_process(&dir.path().join(LOCK));
    let refused = ProfileClaim::claim(dir.path());
    let err = refused.err().expect("held profile is refused");
    assert_eq!(err.to_string(), RUNNING);
    assert!(is_profile_in_use(&err));
    drop(_holder);
    let claim = ProfileClaim::claim(dir.path()).expect("released profile claims");
    drop(claim);
}

#[tokio::test]
async fn a_second_process_lock_refuses_core_open() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::quiet();
    let holder = hold_as_another_process(&dir.path().join(LOCK));
    let refused = Core::open(Config::new(dir.path().to_path_buf()), host.clone());
    let err = refused.err().expect("held profile refuses the core");
    assert_eq!(err.to_string(), RUNNING);
    drop(holder);
    let core = Arc::new(
        Core::open(Config::new(dir.path().to_path_buf()), host.clone()).expect("profile opens"),
    );
    let lock = dir.path().join(LOCK);
    {
        let probe = File::open(&lock).expect("lock file");
        assert!(probe.try_lock().is_err(), "an open core holds the lock");
    }
    core.close().await;
    {
        let probe = File::open(&lock).expect("lock file");
        probe.try_lock().expect("a closed core releases the lock");
    }
    let reopened = Core::open(Config::new(dir.path().to_path_buf()), host.clone());
    assert!(
        reopened.is_ok(),
        "a closed profile reopens: {:?}",
        reopened.err().map(|cause| cause.to_string())
    );
    reopened.expect("reopened").close().await;
}

#[tokio::test]
async fn cleanup_before_release_runs_while_the_profile_is_still_held() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::quiet();
    let core = Core::open(Config::new(dir.path().to_path_buf()), host.clone()).expect("opens");
    let lock = dir.path().join(LOCK);
    let held = Arc::new(std::sync::Mutex::new(None));
    {
        let held = Arc::clone(&held);
        core.before_release(move || {
            let probe = File::open(&lock).expect("lock file");
            *held.lock().unwrap() = Some(probe.try_lock().is_err());
        });
    }
    core.close().await;
    assert_eq!(*held.lock().unwrap(), Some(true), "ran, with the lock held");
    let probe = File::open(dir.path().join(LOCK)).expect("lock file");
    probe.try_lock().expect("a closed core releases the lock");
}
