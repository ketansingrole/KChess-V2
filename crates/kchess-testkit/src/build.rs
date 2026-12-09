use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub fn workspace_binary(package: &str, name: &str) -> io::Result<Built> {
    let profile = profile_dir()?;
    let mut command = build_command(Path::new(env!("CARGO")), &profile, package, name);
    built(&profile, name, &run_key(), || {
        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for the build it needs"
        )]
        let status = command.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("{name} did not build: {status}")))
        }
    })
}

pub struct Built {
    path: PathBuf,
    _lock: File,
}

impl Built {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn copy_to(&self, dest: &Path) -> io::Result<()> {
        let same = std::fs::read(&self.path)
            .ok()
            .zip(std::fs::read(dest).ok())
            .is_some_and(|(binary, copy)| binary == copy);
        if same {
            return Ok(());
        }
        let mut partial = dest.as_os_str().to_owned();
        partial.push(format!(".{}.partial", std::process::id()));
        let partial = PathBuf::from(partial);
        std::fs::copy(&self.path, &partial)?;
        std::fs::rename(&partial, dest)
    }
}

fn built(
    profile: &Path,
    name: &str,
    run: &str,
    build: impl FnOnce() -> io::Result<()>,
) -> io::Result<Built> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(profile.join(".kchess-test-builds.lock"))?;
    lock.lock()?;
    let path = profile.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let stamp = profile.join(format!("{name}.test-run"));
    let current = std::fs::read_to_string(&stamp).is_ok_and(|built| built == run);
    if !current || !path.exists() {
        build()?;
        std::fs::write(&stamp, run)?;
    }
    Ok(Built { path, _lock: lock })
}

fn run_key() -> String {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        kchess_host::env::var("NEXTEST_RUN_ID").unwrap_or_else(|| {
            let started = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            format!("process {} at {started}", std::process::id())
        })
    })
    .clone()
}

pub const LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];

fn profile_dir() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let locked = |folder: &Path| LOCKS.iter().any(|lock| folder.join(lock).is_file());
    profile_of(&exe, locked)
        .ok_or_else(|| io::Error::other(format!("{} is in no Cargo profile", exe.display())))
}

fn profile_of(exe: &Path, is_profile: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    exe.ancestors()
        .skip(1)
        .find(|folder| is_profile(folder))
        .filter(|profile| profile.parent().is_some())
        .map(Path::to_path_buf)
}

fn build_command(cargo: &Path, profile: &Path, package: &str, name: &str) -> Command {
    let mut build = Command::new(cargo);
    build.args(["build", "-q", "--locked", "-p", package, "--bin", name]);
    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(is_package_variable) {
            build.env_remove(key);
        }
    }
    build
        .arg("--target-dir")
        .arg(profile.parent().unwrap_or(profile));
    if profile.file_name().is_some_and(|name| name == "release") {
        build.arg("--release");
    }
    build
}

pub fn is_package_variable(key: &str) -> bool {
    key.starts_with("CARGO_PKG_")
        || key.starts_with("CARGO_BIN_EXE_")
        || matches!(
            key,
            "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_CRATE_NAME"
                | "CARGO_PRIMARY_PACKAGE"
                | "CARGO_TARGET_TMPDIR"
                | "CARGO_BIN_NAME"
                | "OUT_DIR"
        )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::ffi::OsStr;
    use std::time::{Duration, SystemTime};

    use super::*;

    fn making<'a>(
        profile: &'a Path,
        content: &'a str,
        builds: &'a Cell<usize>,
    ) -> impl FnOnce() -> io::Result<()> + 'a {
        move || {
            builds.set(builds.get() + 1);
            let path = profile.join(format!("tool{}", std::env::consts::EXE_SUFFIX));
            std::fs::write(path, content)
        }
    }

    #[test]
    fn a_run_builds_once() {
        let profile = tempfile::tempdir().unwrap();
        let builds = Cell::new(0);
        let first = built(
            profile.path(),
            "tool",
            "run 1",
            making(profile.path(), "1", &builds),
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(first.path()).unwrap(), "1");
        drop(first);
        let again = built(
            profile.path(),
            "tool",
            "run 1",
            making(profile.path(), "2", &builds),
        )
        .unwrap();
        assert_eq!(builds.get(), 1, "the run built it already");
        assert_eq!(std::fs::read_to_string(again.path()).unwrap(), "1");
        drop(again);
        let next = built(
            profile.path(),
            "tool",
            "run 2",
            making(profile.path(), "3", &builds),
        )
        .unwrap();
        assert_eq!(builds.get(), 2);
        assert_eq!(std::fs::read_to_string(next.path()).unwrap(), "3");
    }

    #[test]
    fn a_binary_gone_since_is_built_again() {
        let profile = tempfile::tempdir().unwrap();
        let builds = Cell::new(0);
        let first = built(
            profile.path(),
            "tool",
            "run",
            making(profile.path(), "1", &builds),
        )
        .unwrap();
        std::fs::remove_file(first.path()).unwrap();
        drop(first);
        let again = built(
            profile.path(),
            "tool",
            "run",
            making(profile.path(), "2", &builds),
        )
        .unwrap();
        assert_eq!(builds.get(), 2);
        assert!(again.path().exists());
    }

    #[test]
    fn the_lock_is_held_until_the_binary_is_dropped() {
        let profile = tempfile::tempdir().unwrap();
        let builds = Cell::new(0);
        let held = built(
            profile.path(),
            "tool",
            "run",
            making(profile.path(), "1", &builds),
        )
        .unwrap();
        let lock = File::open(profile.path().join(".kchess-test-builds.lock")).unwrap();
        assert!(matches!(
            lock.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        drop(held);
        lock.try_lock().expect("free once dropped");
    }

    #[test]
    fn a_copy_is_whole_and_written_only_when_it_differs() {
        let profile = tempfile::tempdir().unwrap();
        let builds = Cell::new(0);
        let binary = built(
            profile.path(),
            "tool",
            "run",
            making(profile.path(), "1", &builds),
        )
        .unwrap();
        let dest = profile.path().join("copy");
        binary.copy_to(&dest).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "1");
        let leftovers: Vec<_> = std::fs::read_dir(profile.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().ends_with(".partial"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        let old = SystemTime::now() - Duration::from_secs(3600);
        File::options()
            .write(true)
            .open(&dest)
            .unwrap()
            .set_modified(old)
            .unwrap();
        binary.copy_to(&dest).unwrap();
        let modified = std::fs::metadata(&dest).unwrap().modified().unwrap();
        assert_eq!(modified, old);

        std::fs::write(&dest, "stale").unwrap();
        binary.copy_to(&dest).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "1");
    }

    #[test]
    fn the_run_is_nextests_or_this_process() {
        let key = run_key();
        assert_eq!(run_key(), key, "the same for the whole process");
        match kchess_host::env::var("NEXTEST_RUN_ID") {
            Some(run) => assert_eq!(key, run),
            None => assert!(key.starts_with(&format!("process {} at ", std::process::id()))),
        }
    }

    #[test]
    fn the_profile_is_the_tests_own() {
        let profile = profile_dir().unwrap();
        let exe = std::env::current_exe().unwrap();
        assert!(exe.starts_with(&profile), "{exe:?} in {profile:?}");
        assert!(profile.join(".cargo-lock").is_file());
    }

    #[test]
    fn the_profile_is_the_nearest_locked_folder_above_the_test() {
        let locked = |folder: &Path| {
            [Path::new("/w/target/debug"), Path::new("/w/target/release")].contains(&folder)
        };
        let new = Path::new("/w/target/debug/build/kchess-cli/64f4467b/out/cli-64f4467b");
        let old = Path::new("/w/target/release/deps/cli-64f4467b");
        assert_eq!(
            profile_of(new, locked),
            Some(PathBuf::from("/w/target/debug"))
        );
        assert_eq!(
            profile_of(old, locked),
            Some(PathBuf::from("/w/target/release"))
        );
        let cov = Path::new("/w/target/debug/cov/debug/build/x/1/out/x-1");
        assert_eq!(
            profile_of(cov, |folder| folder.ends_with("debug")),
            Some(PathBuf::from("/w/target/debug/cov/debug"))
        );
        assert_eq!(profile_of(new, |_| false), None);
        assert_eq!(profile_of(Path::new("/w/target/debug"), locked), None);
        assert_eq!(
            profile_of(Path::new("/x"), |folder| folder == Path::new("/")),
            None
        );
        assert_eq!(
            LOCKS,
            [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"]
        );
    }

    #[test]
    fn the_build_is_of_the_binary_in_the_tests_target_folder() {
        let target = Path::new("/work/target");
        let args = |profile: &str| -> Vec<String> {
            build_command(Path::new("cargo"), &target.join(profile), "pkg", "tool")
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let mut debug = vec!["build", "-q", "--locked", "-p", "pkg", "--bin", "tool"];
        debug.extend(["--target-dir", "/work/target"]);
        assert_eq!(args("debug"), debug);
        let mut release = debug.clone();
        release.push("--release");
        assert_eq!(args("release"), release);
    }

    #[test]
    fn the_build_leaves_out_the_tests_package() {
        let build = build_command(Path::new("cargo"), Path::new("/t/debug"), "pkg", "tool");
        let removed: Vec<&OsStr> = build
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key)
            .collect();
        assert!(
            removed.contains(&OsStr::new("CARGO_MANIFEST_DIR")),
            "{removed:?}"
        );
        for key in removed {
            assert!(is_package_variable(key.to_str().unwrap()), "{key:?}");
        }
    }

    #[test]
    fn cargos_package_variables_are_told_apart() {
        for key in [
            "CARGO_PKG_NAME",
            "CARGO_PKG_VERSION_MAJOR",
            "CARGO_BIN_EXE_tool",
            "CARGO_MANIFEST_DIR",
            "CARGO_MANIFEST_PATH",
            "CARGO_CRATE_NAME",
            "CARGO_PRIMARY_PACKAGE",
            "CARGO_TARGET_TMPDIR",
            "CARGO_BIN_NAME",
            "OUT_DIR",
        ] {
            assert!(is_package_variable(key), "{key}");
        }
        for key in [
            "CARGO",
            "CARGO_HOME",
            "CARGO_TARGET_DIR",
            "CARGO_INCREMENTAL",
            "CARGO_BUILD_JOBS",
            "PATH",
            "RUSTFLAGS",
        ] {
            assert!(!is_package_variable(key), "{key}");
        }
    }
}
