#![allow(
    clippy::disallowed_methods,
    reason = "a test waits for the programs it runs, on its own thread (allowed: some platforms run none)"
)]
use super::{
    BRIDGE_FOLDER, INSTALLING, Install, InstallLock, Package, Release, Signer, Workspace, aside,
    asset_name, detect, download_signed, downloads_in, incoming, last_install_error, latest, offer,
    parse_version, rename_bridge_folder, replace_by, signed_alike, swap_file, tidy,
};
use sha2::{Digest, Sha256};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

/// "Could not download the checksums" failed one full run in forty with nothing logged; a
/// failure's log line now carries the error and each cause under it.
#[test]
fn a_failed_request_logs_every_cause() {
    #[derive(Debug)]
    struct Request(std::io::Error);
    impl std::fmt::Display for Request {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "error sending request")
        }
    }
    impl std::error::Error for Request {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    let reset = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "connection reset");
    assert_eq!(
        super::causes(&Request(reset)),
        "error sending request: connection reset"
    );
}

/// Held by tests that start processes and by those that check a lock is free once dropped: a
/// process started meanwhile can briefly share another test's lock.
static PROCESSES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn processes() -> std::sync::MutexGuard<'static, ()> {
    PROCESSES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Clean up the kept downloads until `kept` is gone once its holder has let it go: as with
/// `wait_unlocked`, a process another test forks meanwhile holds a copy of its lock until its own
/// exec closes it, so one cleanup straight after the drop can still find it held (Linux CI).
fn wait_pruned(root: &Path, kept: &Path) {
    let started = std::time::Instant::now();
    loop {
        super::prune_kept(root, |_| true);
        if !kept.exists() {
            return;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the kept download stays after its holder let it go"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Wait until the installation's lock is free once its holder has let it go. A process another
/// test forks meanwhile (the end-to-end tests' engines, which do not hold `PROCESSES`) holds a
/// copy of the lock until its own exec closes it, so the lock is given a moment.
fn wait_unlocked(root: &Path, installed: &Path) {
    let started = std::time::Instant::now();
    while InstallLock::take(root, installed).is_err() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the installation stays locked after its holder let it go"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("kchess-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn the_bridge_folder_becomes_kchess_app() {
    let folder = scratch("bridge-folder");
    let bridge = folder.join(BRIDGE_FOLDER);
    std::fs::create_dir_all(bridge.join("Contents")).unwrap();
    assert_eq!(
        rename_bridge_folder(&bridge).unwrap(),
        Some(folder.join("KChess.app"))
    );
    assert!(folder.join("KChess.app/Contents").is_dir() && !bridge.exists());
    assert_eq!(
        rename_bridge_folder(&folder.join("KChess.app")).unwrap(),
        None
    );

    std::fs::create_dir_all(&bridge).unwrap();
    assert_eq!(
        rename_bridge_folder(&bridge).unwrap(),
        None,
        "never over KChess.app"
    );
    assert!(bridge.is_dir());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn only_a_package_updates_itself() {
    let bundle = Path::new("/Applications/KChess.app");
    assert_eq!(
        detect("macos", &bundle.join("Contents/MacOS/kchess"), None),
        Some(Install {
            package: Package::MacZip,
            path: bundle.to_path_buf()
        })
    );
    assert_eq!(
        detect("macos", Path::new("/repo/target/release/KChess"), None),
        None
    );

    let folder = scratch("detect");
    let installed = folder.join("Programs/kchess");
    std::fs::create_dir_all(&installed).unwrap();
    let exe = installed.join("KChess.exe");
    assert_eq!(
        detect("windows", &exe, None),
        None,
        "no uninstaller beside it"
    );
    std::fs::write(installed.join("Uninstall KChess.exe"), "").unwrap();
    assert_eq!(
        detect("windows", &exe, None),
        Some(Install {
            package: Package::WindowsInstaller,
            path: installed.clone()
        })
    );

    let appimage = folder.join("KChess.AppImage");
    std::fs::write(&appimage, "").unwrap();
    let mounted = Path::new("/tmp/.mount_KChess/kchess");
    assert_eq!(
        detect("linux", mounted, Some(appimage.clone())),
        Some(Install {
            package: Package::AppImage,
            path: appimage
        })
    );
    assert_eq!(
        detect("linux", Path::new("/opt/KChess/kchess"), None),
        Some(Install {
            package: Package::Deb,
            path: PathBuf::from("/opt/KChess/kchess")
        })
    );
    assert_eq!(
        detect("linux", Path::new("/home/me/kchess/kchess"), None),
        None
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// Only macOS exchanges two paths in one step; elsewhere a bundle is never replaced.
#[cfg(target_os = "macos")]
#[test]
fn the_new_bundle_takes_the_old_ones_place() {
    let folder = scratch("replace");
    let (installed, staged) = (folder.join("KChess.app"), folder.join("new/KChess.app"));
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(installed.join("kchess"), "old").unwrap();
    std::fs::write(staged.join("kchess"), "new").unwrap();
    super::replace(&staged, &installed).unwrap();
    assert_eq!(
        std::fs::read_to_string(installed.join("kchess")).unwrap(),
        "new"
    );
    assert!(!folder.join(".KChess.app-old").exists());
    assert!(!incoming(&installed).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_interrupted_replacement_leaves_the_installed_app_whole() {
    let folder = scratch("interrupted");
    let installed = folder.join("KChess.app");
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(installed.join("kchess"), "old").unwrap();
    // Stopped halfway through copying the new bundle beside the installed one.
    let partial = incoming(&installed);
    std::fs::create_dir_all(&partial).unwrap();
    std::fs::write(partial.join("half"), "").unwrap();
    let install = Install {
        package: Package::MacZip,
        path: installed.clone(),
    };
    tidy(Some(&install), None);
    assert!(!partial.exists());
    assert_eq!(
        std::fs::read_to_string(installed.join("kchess")).unwrap(),
        "old"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// Where the disk cannot exchange the two bundles, nothing moves the installed app: a crash
/// between moving it aside and moving the new one in would leave no app to open.
#[test]
fn without_an_exchange_the_installed_app_stays_in_place() {
    let folder = scratch("no-exchange");
    let (installed, staged) = (folder.join("KChess.app"), folder.join("new/KChess.app"));
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(installed.join("kchess"), "old").unwrap();
    std::fs::write(staged.join("kchess"), "new").unwrap();
    let unsupported = |_: &Path, _: &Path| Err(std::io::ErrorKind::Unsupported.into());
    let failed = replace_by(&staged, &installed, unsupported).unwrap_err();
    assert!(failed.contains("Install the update by hand"), "{failed}");
    assert_eq!(
        std::fs::read_to_string(installed.join("kchess")).unwrap(),
        "old"
    );
    assert!(!aside(&installed).exists());
    assert!(!incoming(&installed).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

/// Two KChess processes from one installation: only one installs at a time, and a start
/// meanwhile leaves the installer's new copy alone.
#[test]
fn one_installer_at_a_time_for_each_installation() {
    let _processes = processes();
    let folder = scratch("install-lock");
    let root = downloads_in(&folder.join("cache")).unwrap();
    let installed = folder.join("KChess.AppImage");
    std::fs::write(&installed, "old").unwrap();
    let install = Install {
        package: Package::AppImage,
        path: installed.clone(),
    };
    let first = InstallLock::take(&root, &installed).unwrap();
    let second = InstallLock::take(&root, &installed).err().unwrap();
    assert!(second.contains("Another KChess is installing"), "{second}");
    // Paused after putting the new copy beside the installed one.
    std::fs::write(incoming(&installed), "new").unwrap();
    tidy(Some(&install), Some(&root));
    assert!(incoming(&installed).exists(), "the installer's copy stays");
    // An app starting clears stopped apps' folders, never an installer's files.
    let package = InstallLock::path(&root, &installed).with_extension("deb");
    std::fs::write(&package, "deb").unwrap();
    let _workspace = Workspace::open(&root).unwrap();
    assert!(InstallLock::path(&root, &installed).exists());
    assert!(package.exists());
    drop(first);
    wait_unlocked(&root, &installed);
    tidy(Some(&install), Some(&root));
    assert!(
        !incoming(&installed).exists(),
        "an interrupted install is tidied"
    );
    assert!(InstallLock::take(&root, &installed).is_ok());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A .deb whose helper stopped before installing it goes on the next start, once no helper
/// holds the installation; one that failed is reported once.
#[test]
fn a_deb_helpers_package_and_failure_outlive_the_app() {
    let _processes = processes();
    let folder = scratch("deb-helper");
    let root = downloads_in(&folder.join("cache")).unwrap();
    let install = Install {
        package: Package::Deb,
        path: folder.join("kchess"),
    };
    let held = InstallLock::path(&root, &install.path);
    assert!(
        held.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(INSTALLING)
    );
    let package = held.with_extension("deb");
    std::fs::write(&package, "deb").unwrap();
    // The helper still waits for a password: its package stays.
    let helper = InstallLock::take(&root, &install.path).unwrap();
    tidy(Some(&install), Some(&root));
    assert!(package.exists());
    drop(helper);
    wait_unlocked(&root, &install.path);
    tidy(Some(&install), Some(&root));
    assert!(!package.exists());
    // An earlier version's helper notes only that it failed.
    std::fs::write(held.with_extension("failed"), "failed").unwrap();
    assert!(last_install_error(Some(&install), Some(&root)).is_some());
    assert_eq!(last_install_error(Some(&install), Some(&root)), None);
    // Installed, or the password prompt dismissed: nothing to show. A failure is, once.
    let outcome = held.with_extension("outcome");
    for quiet in ["0\n", "126\n"] {
        std::fs::write(&outcome, quiet).unwrap();
        assert_eq!(last_install_error(Some(&install), Some(&root)), None);
        assert!(!outcome.exists());
    }
    std::fs::write(&outcome, "1\ndpkg: error processing archive\n").unwrap();
    assert!(last_install_error(Some(&install), Some(&root)).is_some());
    assert_eq!(last_install_error(Some(&install), Some(&root)), None);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Review 2026-10-27 #7: install-on-quit's helper waited for the password while the app's
/// download folder, and the .deb in it, were the exited app's, so a KChess started meanwhile
/// deleted the package before dpkg opened it, and the failure went unseen. The helper now
/// owns the package and the installation's lock until the package manager is done, and the
/// next start reads what happened.
#[cfg(unix)]
#[test]
fn a_start_while_the_deb_helper_waits_for_a_password_leaves_its_package() {
    use std::os::unix::fs::PermissionsExt as _;
    let _processes = processes();
    let folder = scratch("deb-relaunch");
    let root = downloads_in(&folder.join("cache")).unwrap();
    let install = Install {
        package: Package::Deb,
        path: folder.join("kchess"),
    };
    let app = Workspace::open(&root).unwrap();
    let staged = app.path.join("KChess.deb");
    std::fs::write(&staged, "deb").unwrap();
    // Stands in for `pkexec dpkg -i PACKAGE`: waits (for a password) until answered, reads
    // the package as dpkg would, then fails as dpkg does.
    let (asked, answer, read) = (
        folder.join("asked"),
        folder.join("answer"),
        folder.join("read"),
    );
    let elevate = folder.join("pkexec");
    std::fs::write(
        &elevate,
        format!(
            "#!/bin/sh\n: > '{asked}'\nwhile [ ! -e '{answer}' ]; do sleep 0.02; done\n\
             cat \"$3\" > '{read}' || exit 9\necho 'dpkg: error processing archive' >&2\n\
             exit 1\n",
            asked = asked.display(),
            answer = answer.display(),
            read = read.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&elevate, std::fs::Permissions::from_mode(0o755)).unwrap();
    // The app quitting: it hands the package and the lock over, then exits.
    let quit = folder.join("quit");
    let mut running = std::process::Command::new("sh")
        .arg("-c")
        .arg(r#"while [ ! -e "$1" ]; do sleep 0.02; done"#)
        .arg("app")
        .arg(&quit)
        .spawn()
        .unwrap();
    let lock = InstallLock::take(&root, &install.path).unwrap();
    let mut helper = super::deb_helper(
        &root,
        &staged,
        &install,
        &lock,
        running.id(),
        elevate.as_os_str(),
    )
    .unwrap();
    let package = InstallLock::path(&root, &install.path).with_extension("deb");
    assert!(!staged.exists() && package.exists(), "the helper's package");
    drop(lock);
    drop(app);
    std::fs::write(&quit, "").unwrap();
    running.wait().unwrap();
    let started = std::time::Instant::now();
    while !asked.exists() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "the helper never asked for permission"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // A KChess starts while the password is asked for: it tidies and clears stopped apps'
    // folders, but the helper's package and lock stay, and there is nothing to report yet.
    tidy(Some(&install), Some(&root));
    let relaunched = Workspace::open(&root).unwrap();
    assert_eq!(last_install_error(Some(&install), Some(&root)), None);
    assert!(
        package.exists(),
        "the package waits for the package manager"
    );
    assert!(InstallLock::take(&root, &install.path).is_err());
    std::fs::write(&answer, "").unwrap();
    assert!(helper.wait().unwrap().success());
    assert_eq!(std::fs::read_to_string(&read).unwrap(), "deb");
    assert!(!package.exists(), "the helper removes its package");
    // The next start says the update was not installed, once.
    drop(relaunched);
    tidy(Some(&install), Some(&root));
    let _next = Workspace::open(&root).unwrap();
    assert_eq!(
        last_install_error(Some(&install), Some(&root)).as_deref(),
        Some("The last update was not installed")
    );
    assert_eq!(last_install_error(Some(&install), Some(&root)), None);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The process finishing an installation after the app exits holds it from the moment it
/// starts: a KChess starting meanwhile neither installs into it nor tidies its package.
#[cfg(unix)]
#[test]
fn an_installer_started_on_quit_keeps_the_installation_until_it_exits() {
    let _processes = processes();
    let folder = scratch("install-handover");
    let root = downloads_in(&folder.join("cache")).unwrap();
    let install = Install {
        package: Package::Deb,
        path: folder.join("kchess"),
    };
    let package = InstallLock::path(&root, &install.path).with_extension("deb");
    std::fs::write(&package, "deb").unwrap();
    let release = folder.join("release");
    let lock = InstallLock::take(&root, &install.path).unwrap();
    // An installer still waiting (for a password, or to finish): moves the lock off its
    // standard input as the helper does, and runs until told to stop.
    let mut installer = std::process::Command::new("sh")
        .arg("-c")
        .arg(r#"exec 9<&0 0</dev/null; while [ ! -e "$1" ]; do sleep 0.02; done"#)
        .arg("installer")
        .arg(&release)
        .stdin(lock.inherited().unwrap())
        .spawn()
        .unwrap();
    // The app has exited.
    drop(lock);
    assert!(InstallLock::take(&root, &install.path).is_err());
    tidy(Some(&install), Some(&root));
    assert!(package.exists(), "the installer's package stays");
    std::fs::write(&release, "").unwrap();
    assert!(installer.wait().unwrap().success());
    // Free once the installer has gone: under the load of three test runs at once a forked
    // copy of the lock outlasted the installer.
    wait_unlocked(&root, &install.path);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn each_running_app_keeps_its_own_downloads() {
    let _processes = processes();
    let folder = scratch("workspaces");
    let root = downloads_in(&folder).unwrap();
    let first = Workspace::open(&root).unwrap();
    let staged = first.path.join("2026.11.0/update");
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, "checked").unwrap();
    // Another app starting (a development build, another profile) leaves it alone.
    let second = Workspace::open(&root).unwrap();
    assert!(staged.exists());
    // Once the first app has stopped, the next one to start clears its folder.
    let stopped = first.path.clone();
    drop(first);
    let _third = Workspace::open(&root).unwrap();
    assert!(!stopped.exists());
    assert!(second.path.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn downloads_never_go_through_a_folder_that_is_not_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = scratch("private");
    let elsewhere = folder.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let cache = folder.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::os::unix::fs::symlink(&elsewhere, cache.join("kchess-update")).unwrap();
    assert!(downloads_in(&cache).is_err(), "a link is refused");
    let fresh = folder.join("fresh");
    let root = downloads_in(&fresh).unwrap();
    for dir in [root.parent().unwrap(), root.as_path()] {
        let mode = std::fs::metadata(dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "only its owner can use {}", dir.display());
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_new_appimage_replaces_the_running_one() {
    let folder = scratch("appimage");
    let (installed, staged) = (folder.join("KChess.AppImage"), folder.join("download"));
    std::fs::write(&installed, "old").unwrap();
    std::fs::write(&staged, "new").unwrap();
    swap_file(&staged, &installed).unwrap();
    assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new");
    assert!(!folder.join(".KChess.AppImage.new").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&installed).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "executable");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_update_is_signed_as_the_app_it_replaces() {
    let developer = Signer {
        valid: true,
        identity: Some("TEAM123".into()),
        app: Some("com.kchess.app".into()),
    };
    assert_eq!(signed_alike(&developer, &developer.clone()), Ok(()));
    let other_team = Signer {
        identity: Some("OTHER".into()),
        ..developer.clone()
    };
    assert!(signed_alike(&developer, &other_team).is_err());
    let ad_hoc = Signer {
        valid: true,
        identity: None,
        app: Some("com.kchess.app".into()),
    };
    assert!(
        signed_alike(&developer, &ad_hoc).is_err(),
        "lost its signer"
    );
    // An ad hoc build accepts another ad hoc build of the same app, never a broken one.
    assert_eq!(signed_alike(&ad_hoc, &ad_hoc.clone()), Ok(()));
    let broken = Signer {
        valid: false,
        ..ad_hoc.clone()
    };
    assert!(signed_alike(&ad_hoc, &broken).is_err());
    let other_app = Signer {
        app: Some("com.example.other".into()),
        ..ad_hoc.clone()
    };
    assert!(signed_alike(&ad_hoc, &other_app).is_err());
    // The way off ad hoc signing: a Developer ID build of the same app.
    let ad_hoc_build = Signer {
        app: developer.app.clone(),
        ..ad_hoc.clone()
    };
    assert_eq!(signed_alike(&ad_hoc_build, &developer), Ok(()));
    // Unsigned (Linux, or Windows without a certificate): the checksum is the check.
    assert_eq!(signed_alike(&Signer::default(), &Signer::default()), Ok(()));
}

#[cfg(target_os = "macos")]
#[test]
fn codesign_reads_who_signed_a_bundle() {
    let _processes = processes();
    use super::signer;
    let folder = scratch("codesign");
    let bundle = |id: &str| {
        let app = folder.join(format!("{id}.app"));
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/kchess")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
                 <key>CFBundleIdentifier</key><string>{id}</string>\
                 <key>CFBundleExecutable</key><string>kchess</string></dict></plist>"
            ),
        )
        .unwrap();
        let signed = std::process::Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app)
            .output()
            .unwrap();
        assert!(signed.status.success());
        app
    };
    let running = signer(Package::MacZip, &bundle("com.kchess.app"));
    assert!(running.valid);
    assert_eq!(running.identity, None, "ad hoc");
    assert_eq!(running.app.as_deref(), Some("com.kchess.app"));
    let other = signer(Package::MacZip, &bundle("com.example.other"));
    assert!(signed_alike(&running, &other).is_err());
    // A file changed after signing breaks the seal.
    let tampered = bundle("com.kchess.app.tampered");
    std::fs::write(tampered.join("Contents/MacOS/kchess"), "changed").unwrap();
    assert!(!signer(Package::MacZip, &tampered).valid);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn release_versions_compare_as_numbers() {
    assert_eq!(
        parse_version("v2026.10.12").map(|version| version.to_string()),
        Some("2026.10.12".into())
    );
    assert!(parse_version("v2026.10.12") > parse_version("2026.9.30"));
    assert!(parse_version("v2026.11.0") > parse_version("2026.10.12"));
    assert_eq!(parse_version("v1.2"), None);
    assert_eq!(parse_version("2026.10.1-beta"), None);
}

#[test]
fn packages_are_named_as_the_release_names_them() {
    let x64 = std::env::consts::ARCH == "x86_64";
    let name = |package| asset_name("2026.11.0", package).unwrap();
    assert!(name(Package::MacZip).starts_with("KChess-2026.11.0-mac-"));
    if x64 {
        assert_eq!(
            name(Package::WindowsInstaller),
            "KChess-2026.11.0-win-x64.exe"
        );
        assert_eq!(
            name(Package::AppImage),
            "KChess-2026.11.0-linux-x86_64.AppImage"
        );
        assert_eq!(name(Package::Deb), "KChess-2026.11.0-linux-amd64.deb");
    }
    let digest = "AB".repeat(32);
    let sums = format!(
        "{digest} *{}\n{}  other.zip\n",
        name(Package::Deb),
        "f".repeat(64)
    );
    assert_eq!(
        kchess_delta::sums::digest_of(&sums, &name(Package::Deb)),
        Some(digest.to_ascii_lowercase())
    );
    assert_eq!(kchess_delta::sums::digest_of(&sums, "missing.zip"), None);
}

/// Serve `files` (path → body) over HTTP on a local port until the test ends; the base URL.
fn serve(files: Vec<(String, Vec<u8>)>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let files = std::sync::Arc::new(files);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let files = std::sync::Arc::clone(&files);
            std::thread::spawn(move || {
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                    request.push(byte[0]);
                }
                let request = String::from_utf8_lossy(&request);
                let path = request.split_whitespace().nth(1).unwrap_or("");
                let found = files.iter().find(|(file, _)| file == path);
                let (status, body) = match found {
                    Some((_, body)) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
                // The client hangs up first, or the response can turn into a reset
                // (`kchess_core::loopback::close_after_client`).
                let _ = stream.set_read_timeout(Some(kchess_core::loopback::HANG_UP_WAIT));
                let _ = std::io::copy(&mut stream, &mut std::io::sink());
            });
        }
    });
    base
}

/// A feed whose latest release is `version`, with `package` and `sums` (given the package's
/// real digest); the feed's URL.
fn feed(version: &str, package: &[u8], sums: impl Fn(&str, &str) -> String) -> String {
    feed_signed(version, package, sums, |_| None)
}

/// `feed`, with `sign` giving the checksums' `SHA256SUMS.txt.sig` (none when `None`).
fn feed_signed(
    version: &str,
    package: &[u8],
    sums: impl Fn(&str, &str) -> String,
    sign: impl Fn(&[u8]) -> Option<String>,
) -> String {
    let name = asset_name(version, Package::AppImage).unwrap();
    let digest: String = Sha256::digest(package)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let sums = sums(&digest, &name).into_bytes();
    let signature = sign(&sums);
    // The release names its assets' URLs, so they are served first.
    let mut files = vec![
        (format!("/{name}"), package.to_vec()),
        ("/SHA256SUMS.txt".into(), sums),
    ];
    if let Some(signature) = &signature {
        files.push(("/SHA256SUMS.txt.sig".into(), signature.clone().into_bytes()));
    }
    let assets = serve(files);
    let mut listed = vec![
        serde_json::json!({ "name": name, "browser_download_url": format!("{assets}/{name}"), "size": package.len() }),
        serde_json::json!({ "name": "SHA256SUMS.txt", "browser_download_url": format!("{assets}/SHA256SUMS.txt") }),
    ];
    if signature.is_some() {
        listed.push(serde_json::json!({ "name": "SHA256SUMS.txt.sig", "browser_download_url": format!("{assets}/SHA256SUMS.txt.sig") }));
    }
    let release = serde_json::json!({
        "tag_name": format!("v{version}"),
        "html_url": "https://example.invalid/release",
        "assets": listed,
    });
    serve(vec![(
        "/repos/ketansingrole/KChess-V2/releases/latest".into(),
        release.to_string().into_bytes(),
    )])
}

/// A server that accepts each connection, answers with `head` (nothing when empty), and then
/// sends nothing more; its base URL.
fn stall(head: &'static str) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let _ = stream.write_all(head.as_bytes());
            open.push(stream);
        }
    });
    base
}

#[test]
fn a_stalled_server_ends_the_download() {
    let folder = scratch("stalled");
    let name = asset_name("2026.11.0", Package::AppImage).unwrap();
    let attempt = |sums: String, package: String| {
        let release: Release = serde_json::from_value(serde_json::json!({
            "tag_name": "v2026.11.0",
            "assets": [
                { "name": name, "browser_download_url": package },
                { "name": "SHA256SUMS.txt", "browser_download_url": sums },
            ],
        }))
        .unwrap();
        let asset = release.assets[0].clone();
        let (progress, _heard) = futures::channel::mpsc::unbounded();
        let target = folder.join("download");
        let started = std::time::Instant::now();
        let result = block_on(unsigned_download(release, asset, target, progress));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        result
    };
    // No answer at all to the checksums.
    let silent = stall("");
    assert_eq!(
        attempt(format!("{silent}/sums"), format!("{silent}/pkg")),
        Err("Could not download the checksums".into())
    );
    // The package stops halfway through its body.
    let sums = serve(vec![(
        "/SHA256SUMS.txt".into(),
        format!("{}  {name}\n", "0".repeat(64)).into_bytes(),
    )]);
    let halfway = stall("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nhalf");
    assert_eq!(
        attempt(format!("{sums}/SHA256SUMS.txt"), format!("{halfway}/pkg")),
        Err("The download stopped".into())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// A server for `body` whose first `drops` answers stop part way through and hang up; with
/// `ranges`, it sends what a `Range: bytes=N-` asks for. Its base URL, and the `Range` each
/// request asked for.
fn flaky(
    body: Vec<u8>,
    drops: usize,
    ranges: bool,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Option<u64>>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&request).to_ascii_lowercase();
            let from = request.lines().find_map(|line| {
                line.strip_prefix("range: bytes=")?
                    .trim_end_matches('-')
                    .trim()
                    .parse::<u64>()
                    .ok()
            });
            let count = {
                let mut asked = heard.lock().unwrap();
                asked.push(from);
                asked.len()
            };
            let start = if ranges {
                from.unwrap_or(0) as usize
            } else {
                0
            };
            let rest = &body[start..];
            let head = if ranges && from.is_some() {
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\n",
                    body.len() - 1,
                    body.len()
                )
            } else {
                "HTTP/1.1 200 OK\r\n".to_string()
            };
            let _ = write!(
                stream,
                "{head}Content-Length: {}\r\nConnection: close\r\n\r\n",
                rest.len()
            );
            if count <= drops {
                // A third of what is left, then the connection goes.
                let _ = stream.write_all(&rest[..rest.len() / 3]);
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Both);
                continue;
            }
            let _ = stream.write_all(rest);
            let _ = stream.set_read_timeout(Some(kchess_core::loopback::HANG_UP_WAIT));
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    (base, asked)
}

/// A download whose connection dropped started over from nothing, so a slow or unsteady link
/// could never finish a 120 MB update; it now carries on from the bytes already received.
#[test]
fn a_dropped_download_resumes_where_it_stopped() {
    let folder = scratch("resume");
    let package: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
    let name = asset_name("2026.11.0", Package::AppImage).unwrap();
    let digest: String = Sha256::digest(&package)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let sums = serve(vec![(
        "/SHA256SUMS.txt".into(),
        format!("{digest}  {name}\n").into_bytes(),
    )]);
    let attempt = |server: String, target: &str| {
        let release: Release = serde_json::from_value(serde_json::json!({
            "tag_name": "v2026.11.0",
            "assets": [
                { "name": name, "browser_download_url": format!("{server}/pkg"), "size": package.len() },
                { "name": "SHA256SUMS.txt", "browser_download_url": format!("{sums}/SHA256SUMS.txt") },
            ],
        }))
        .unwrap();
        let asset = release.assets[0].clone();
        let (progress, _heard) = futures::channel::mpsc::unbounded();
        block_on(unsigned_download(
            release,
            asset,
            folder.join(target),
            progress,
        ))
    };

    // Two drops: each request asks only for what is missing, and the file is whole.
    let (server, asked) = flaky(package.clone(), 2, true);
    let file = attempt(server, "ranged").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), package);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0], None);
    assert!(asked[1].is_some_and(|from| from > 0));
    assert!(asked[2] > asked[1], "each resume starts further on");

    // A server that ignores `Range` sends the whole package again, which replaces the part.
    let (server, _) = flaky(package.clone(), 1, false);
    let file = attempt(server, "whole").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), package);

    // A link that keeps dropping gives up after its resumes.
    let (server, asked) = flaky(package.clone(), usize::MAX, true);
    assert_eq!(attempt(server, "gone"), Err("The download stopped".into()));
    assert_eq!(asked.lock().unwrap().len(), 1 + super::RESUMES as usize);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Each start cleared the last one's download, so quitting before installing meant fetching
/// the whole package again; a checked download is now used again, and a part carries on.
#[test]
fn a_download_is_kept_from_one_start_to_the_next() {
    let folder = scratch("kept");
    let package: Vec<u8> = (0..300_000u32).map(|n| (n % 241) as u8).collect();
    let name = asset_name("2026.11.0", Package::AppImage).unwrap();
    let digest: String = Sha256::digest(&package)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let sums = serve(vec![(
        "/SHA256SUMS.txt".into(),
        format!("{digest}  {name}\n").into_bytes(),
    )]);
    let attempt = |server: &str| {
        let release: Release = serde_json::from_value(serde_json::json!({
            "tag_name": "v2026.11.0",
            "assets": [
                { "name": name, "browser_download_url": format!("{server}/pkg"), "size": package.len() },
                { "name": "SHA256SUMS.txt", "browser_download_url": format!("{sums}/SHA256SUMS.txt") },
            ],
        }))
        .unwrap();
        let asset = release.assets[0].clone();
        let (progress, heard) = futures::channel::mpsc::unbounded();
        let result = block_on(unsigned_download(release, asset, folder.clone(), progress));
        (
            result,
            futures::executor::block_on_stream(heard).collect::<Vec<_>>(),
        )
    };
    let part = folder.join(format!("{name}.part"));

    // What an earlier start received, its first third, is asked for no more.
    std::fs::write(&part, &package[..100_000]).unwrap();
    let (server, asked) = flaky(package.clone(), 0, true);
    let (file, heard) = attempt(&server);
    assert_eq!(std::fs::read(file.unwrap()).unwrap(), package);
    assert_eq!(*asked.lock().unwrap(), vec![Some(100_000)]);
    assert!(!part.exists());
    assert_eq!(heard.last(), Some(&(300_000, 300_000)));

    // The checked package is used again without fetching it.
    let (server, asked) = flaky(package.clone(), 0, true);
    let (file, heard) = attempt(&server);
    assert_eq!(std::fs::read(file.unwrap()).unwrap(), package);
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(heard, vec![(300_000, 300_000)]);

    // A kept package or part that is not this one's is fetched again, whole.
    std::fs::write(folder.join(&name), b"something else").unwrap();
    std::fs::write(&part, vec![7u8; 50_000]).unwrap();
    let (server, asked) = flaky(package.clone(), 0, true);
    let (file, _) = attempt(&server);
    assert_eq!(std::fs::read(file.unwrap()).unwrap(), package);
    assert_eq!(*asked.lock().unwrap(), vec![Some(50_000), None]);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A download reports a step at a time, not once for every chunk the server sends.
#[test]
fn progress_is_reported_a_step_at_a_time() {
    let folder = scratch("progress");
    let package = vec![1u8; 5 * super::PROGRESS_STEP as usize + 123];
    let url = feed("2026.11.0", &package, |digest, name| {
        format!("{digest}  {name}\n")
    });
    let heard = block_on(async move {
        let release: Release = latest(url).await.unwrap();
        let asset = release.assets[0].clone();
        let (progress, heard) = futures::channel::mpsc::unbounded();
        unsigned_download(release, asset, folder.join("pkg"), progress)
            .await
            .unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        futures::executor::block_on_stream(heard).collect::<Vec<_>>()
    });
    let total = package.len() as u64;
    assert!(heard.len() <= 6, "{} reports", heard.len());
    assert_eq!(heard.last(), Some(&(total, total)));
}

/// Only the version being downloaded is kept, never one another KChess is downloading.
#[test]
fn old_kept_downloads_are_removed() {
    let _processes = processes();
    let root = scratch("prune");
    let kept = |version: &str| super::kept_folder(&root, version);
    for version in ["2026.10.1", "2026.11.0", "2026.12.0", "junk"] {
        std::fs::create_dir_all(kept(version)).unwrap();
    }
    let busy = std::fs::File::create(kept("2026.10.1").join(".lock")).unwrap();
    busy.lock().unwrap();
    // Another KChess offers 2026.10.2 as ready: a newer download here once removed it, and
    // installing it there failed.
    std::fs::create_dir_all(kept("2026.10.2")).unwrap();
    let ready = kept("2026.10.2").join("KChess.AppImage");
    std::fs::write(&ready, "package").unwrap();
    let held = super::hold_kept(&kept("2026.10.2")).expect("held");
    let current = parse_version("2026.11.0");
    super::prune_kept(&root, |version| version.is_none() || version <= current);
    assert!(kept("2026.10.1").exists(), "still being downloaded");
    assert!(ready.exists(), "offered elsewhere");
    assert!(!kept("2026.11.0").exists() && !kept("junk").exists());
    assert!(kept("2026.12.0").exists());
    drop(busy);
    drop(held);
    super::prune_kept(&root, |version| version.is_none() || version <= current);
    assert!(!kept("2026.10.2").exists(), "no longer offered");

    // A running app's start never clears the kept downloads.
    super::clear_stopped(&root);
    assert!(kept("2026.12.0").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_partial_answer_says_where_it_starts() {
    use super::content_range;
    assert_eq!(content_range("bytes 100-199/1000"), Some((100, Some(1000))));
    assert_eq!(content_range("bytes 5-9/*"), Some((5, None)));
    assert_eq!(content_range("items 1-2/3"), None);
}

fn block_on<T: Send + 'static>(work: impl std::future::Future<Output = T> + Send + 'static) -> T {
    futures::executor::block_on(super::on_runtime(work)).unwrap()
}

/// A download over a feed whose checksums carry no signature, as these tests serve: what the
/// download does is under test here, not the release key (`an_update_needs_checksums_signed_by_the_release_key`).
async fn unsigned_download(
    release: Release,
    asset: super::Asset,
    folder: PathBuf,
    progress: futures::channel::mpsc::UnboundedSender<(u64, u64)>,
) -> Result<PathBuf, String> {
    download_signed(release, asset, folder, progress, None)
        .await
        .map(|downloaded| downloaded.path)
}

async fn check_and_download(feed: String, folder: PathBuf) -> Result<PathBuf, String> {
    check_and_download_signed(feed, folder, None).await
}

async fn check_and_download_signed(
    feed: String,
    folder: PathBuf,
    key: Option<Vec<u8>>,
) -> Result<PathBuf, String> {
    check_and_download_held(feed, folder, key)
        .await
        .map(|downloaded| downloaded.path)
}

async fn check_and_download_held(
    feed: String,
    folder: PathBuf,
    key: Option<Vec<u8>>,
) -> Result<super::Downloaded, String> {
    let release: Release = latest(feed).await?;
    let version =
        offer(&release, "2026.10.12", Some(Package::AppImage)).ok_or("no update offered")?;
    let name = asset_name(&version, Package::AppImage).unwrap();
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .cloned()
        .unwrap();
    let (progress, _heard) = futures::channel::mpsc::unbounded();
    super::download_signed(release, asset, folder, progress, key).await
}

fn key_pair() -> ring::signature::Ed25519KeyPair {
    let random = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&random).unwrap();
    ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A release whose packages and checksums were both replaced (anyone who can change release
/// assets can rewrite SHA256SUMS.txt) is refused: the checksums must carry the release
/// key's signature.
#[test]
fn an_update_needs_checksums_signed_by_the_release_key() {
    use ring::signature::KeyPair as _;
    let folder = scratch("signed");
    let package = b"the new KChess".to_vec();
    let release_key = key_pair();
    let public = release_key.public_key().as_ref().to_vec();
    let sums = |digest: &str, name: &str| format!("{digest}  {name}\n");

    let url = feed_signed("2026.11.0", &package, sums, |sums| {
        Some(base64(release_key.sign(sums).as_ref()))
    });
    let file = block_on(check_and_download_signed(
        url,
        folder.join("ok"),
        Some(public.clone()),
    ))
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), package);

    let url = feed("2026.11.0", &package, sums);
    assert_eq!(
        block_on(check_and_download_signed(
            url,
            folder.join("unsigned"),
            Some(public.clone())
        )),
        Err("The release's checksums are not signed".into())
    );

    let other_key = key_pair();
    let url = feed_signed("2026.11.0", &package, sums, |sums| {
        Some(base64(other_key.sign(sums).as_ref()))
    });
    assert_eq!(
        block_on(check_and_download_signed(
            url,
            folder.join("forged"),
            Some(public.clone())
        )),
        Err("The release's checksums are not signed by KChess".into())
    );
    assert!(!folder.join("forged").exists(), "nothing downloaded");

    let url = feed_signed("2026.11.0", &package, sums, |_| Some("not base64!".into()));
    assert_eq!(
        block_on(check_and_download_signed(
            url,
            folder.join("garbled"),
            Some(public)
        )),
        Err("The release's checksum signature could not be read".into())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_release_key_file_holds_one_key_or_none() {
    let committed = include_str!("../../update-key.pub");
    let has_key_line = committed
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
    assert_eq!(super::update_key().is_some(), has_key_line);
}

#[test]
fn a_developer_id_update_must_be_signed_through_apple() {
    assert_eq!(
        super::developer_requirement("com.kchess.app", "TEAM123"),
        "=anchor apple generic and identifier \"com.kchess.app\" \
         and certificate leaf[subject.OU] = \"TEAM123\""
    );
}

/// A finished download comes back already held: its folder was let go between the download's
/// lock and the hold taken by the app, and another KChess's cleanup could remove it there.
/// An update patch was let go as its download ended, before the rebuild read it: another
/// KChess's cleanup in between removed it, and the whole package was downloaded instead.
#[test]
fn a_patch_is_held_while_it_is_rebuilt() {
    let _processes = processes();
    let root = scratch("held-patch");
    let package = b"the update patch".to_vec();
    let url = feed("2026.11.0", &package, |digest, name| {
        format!("{digest}  {name}\n")
    });
    let kept = super::kept_folder(&root, "2026.11.0");
    let downloaded = block_on(check_and_download_held(url, kept.clone(), None)).unwrap();
    let read = super::while_held(downloaded, |file| {
        super::prune_kept(&root, |_| true);
        std::fs::read(file).ok()
    });
    assert_eq!(
        read,
        Some(package),
        "the patch is still there to rebuild from"
    );
    wait_pruned(&root, &kept);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_finished_download_is_held_until_it_is_let_go() {
    let _processes = processes();
    let root = scratch("held");
    let package = b"the new KChess".to_vec();
    let url = feed("2026.11.0", &package, |digest, name| {
        format!("{digest}  {name}\n")
    });
    let kept = super::kept_folder(&root, "2026.11.0");
    let downloaded = block_on(check_and_download_held(url, kept.clone(), None)).unwrap();
    super::prune_kept(&root, |_| true);
    assert!(downloaded.path.exists(), "held by this app");
    drop(downloaded);
    wait_pruned(&root, &kept);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_update_is_found_downloaded_and_checked_from_a_feed() {
    let folder = scratch("feed");
    let package = b"the new KChess".to_vec();
    let url = feed("2026.11.0", &package, |digest, name| {
        format!("{digest}  {name}\n")
    });
    let file = block_on(check_and_download(url, folder.join("ok"))).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), package);

    // A package that does not match its checksum is deleted, never staged.
    let url = feed("2026.11.0", &package, |_, name| {
        format!("{}  {name}\n", "0".repeat(64))
    });
    let refused = block_on(check_and_download(url, folder.join("bad")));
    assert_eq!(
        refused,
        Err("The downloaded update did not match its checksum".into())
    );
    let left: Vec<_> = std::fs::read_dir(folder.join("bad"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name != ".lock")
        .collect();
    assert!(left.is_empty(), "nothing of it is kept: {left:?}");

    let url = feed("2026.11.0", &package, |_, _| "abc  other.zip\n".into());
    assert_eq!(
        block_on(check_and_download(url, folder.join("none"))),
        Err("The release lists no checksum for this package".into())
    );

    // The running version, or one without this platform's package, is not offered.
    let url = feed("2026.10.12", &package, |digest, name| {
        format!("{digest}  {name}\n")
    });
    assert_eq!(
        block_on(check_and_download(url, folder.join("same"))),
        Err("no update offered".into())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// A server whose `n`th request is answered with `answers[n]` (the last one from then on):
/// its base URL, and how many requests it heard.
fn answers(
    answers: Vec<(&'static str, Vec<u8>)>,
) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heard = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let count = heard.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (status, body) = &answers[count.min(answers.len() - 1)];
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
            let _ = stream.set_read_timeout(Some(kchess_core::loopback::HANG_UP_WAIT));
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    (base, asked)
}

/// A check that met a busy server showed an error until the next check six hours later; it
/// now asks again at once, and gives up straight away only on an answer that will not change.
#[test]
fn a_check_tries_again_after_a_server_error() {
    use std::sync::atomic::Ordering::SeqCst;
    let release = serde_json::json!({ "tag_name": "v2026.11.0", "assets": [] })
        .to_string()
        .into_bytes();
    let busy = ("503 Service Unavailable", Vec::new());

    let (feed, asked) = answers(vec![busy.clone(), ("200 OK", release.clone())]);
    let found = block_on(latest(feed)).map(|release| release.tag_name);
    assert_eq!(found, Ok("v2026.11.0".to_string()));
    assert_eq!(asked.load(SeqCst), 2);

    let (feed, asked) = answers(vec![busy.clone()]);
    assert_eq!(
        block_on(latest(feed)).err(),
        Some("The update server answered 503 Service Unavailable.".to_string())
    );
    assert_eq!(asked.load(SeqCst), super::TRIES as usize);

    let (feed, asked) = answers(vec![
        ("429 Too Many Requests", Vec::new()),
        ("200 OK", release),
    ]);
    assert!(block_on(latest(feed)).is_ok());
    assert_eq!(asked.load(SeqCst), 2);

    let (feed, asked) = answers(vec![("404 Not Found", Vec::new())]);
    assert_eq!(
        block_on(latest(feed)).err(),
        Some("The update server answered 404 Not Found.".to_string())
    );
    assert_eq!(asked.load(SeqCst), 1);

    // An answer cut short is tried again too.
    let (feed, asked) = answers(vec![("200 OK", b"{\"tag".to_vec()), busy]);
    assert_eq!(
        block_on(latest(feed)).err(),
        Some("The update server answered 503 Service Unavailable.".to_string())
    );
    assert_eq!(asked.load(SeqCst), super::TRIES as usize);
}

/// The checksums are a few hundred bytes; one dropped request for them failed the whole update.
#[test]
fn the_checksums_are_asked_for_again() {
    use std::sync::atomic::Ordering::SeqCst;
    let folder = scratch("sums-again");
    let package = b"the package".to_vec();
    let name = asset_name("2026.11.0", Package::AppImage).unwrap();
    let digest: String = Sha256::digest(&package)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let files = serve(vec![("/pkg".into(), package.clone())]);
    let attempt = |sums: String| {
        let release: Release = serde_json::from_value(serde_json::json!({
            "tag_name": "v2026.11.0",
            "assets": [
                { "name": name, "browser_download_url": format!("{files}/pkg"), "size": package.len() },
                { "name": "SHA256SUMS.txt", "browser_download_url": sums },
            ],
        }))
        .unwrap();
        let asset = release.assets[0].clone();
        let (progress, _heard) = futures::channel::mpsc::unbounded();
        let target = folder.join(format!("{}", rand_name()));
        block_on(unsigned_download(release, asset, target, progress))
    };
    let listed = format!("{digest}  {name}\n").into_bytes();
    let (sums, asked) = answers(vec![
        ("500 Internal Server Error", Vec::new()),
        ("502 Bad Gateway", Vec::new()),
        ("200 OK", listed.clone()),
    ]);
    let file = attempt(sums).unwrap();
    assert_eq!(std::fs::read(file).unwrap(), package);
    assert_eq!(asked.load(SeqCst), 3);

    let (sums, asked) = answers(vec![("403 Forbidden", Vec::new()), ("200 OK", listed)]);
    assert_eq!(
        attempt(sums),
        Err("Could not download the checksums".into())
    );
    assert_eq!(asked.load(SeqCst), 1);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A name no other attempt in this test uses.
fn rand_name() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
}

/// Bytes that compress no more than a program's.
fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut state = seed.max(1);
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The patch from `old` to `new` (release 2026.11.0 to 2026.11.1), with `extras`.
fn patch_between(
    old: &kchess_delta::Tree,
    new: &kchess_delta::Tree,
    extras: &[(String, Vec<u8>)],
) -> Vec<u8> {
    let mut out = Vec::new();
    kchess_delta::build("2026.11.0", "2026.11.1", old, new, extras, &mut out).unwrap();
    out
}

fn file_node(data: &[u8], executable: bool) -> kchess_delta::Node {
    kchess_delta::Node::File {
        data: data.to_vec(),
        executable,
    }
}

/// An update downloaded the whole 120 MB package even when one program in it changed; it now
/// downloads the release's patch from this version and rebuilds the rest from the installed
/// files. When those are not the files the patch starts from (someone deleted one), or there is
/// no installation to start from, the whole package is downloaded as before.
#[test]
fn an_update_comes_by_its_patch_and_else_whole() {
    use std::sync::atomic::Ordering::SeqCst;
    let root = scratch("patched-update");
    let old = noise(5, 300_000);
    let mut new = old.clone();
    new[150_000..150_020].copy_from_slice(b"twenty changed bytes");
    let tree = |data: &[u8]| {
        let mut tree = kchess_delta::Tree::new();
        tree.insert(kchess_delta::APPIMAGE, file_node(data, true));
        tree
    };
    let delta = patch_between(&tree(&old), &tree(&new), &[]);
    assert!(delta.len() < new.len() / 10, "{} bytes", delta.len());

    let name = asset_name("2026.11.1", Package::AppImage).unwrap();
    let patch_name = super::patch::asset_name(&name, "2026.11.0").unwrap();
    let sums = format!(
        "{}  {name}\n{}  {patch_name}\n",
        hex_digest(&new),
        hex_digest(&delta)
    );
    let files = serve(vec![
        ("/SHA256SUMS.txt".into(), sums.into_bytes()),
        ("/patch".into(), delta.clone()),
    ]);
    let (whole, asked) = answers(vec![("200 OK", new.clone())]);
    let release: Release = serde_json::from_value(serde_json::json!({
        "tag_name": "v2026.11.1",
        "assets": [
            { "name": name, "browser_download_url": format!("{whole}/pkg"), "size": new.len() },
            { "name": patch_name, "browser_download_url": format!("{files}/patch"), "size": delta.len() },
            { "name": "SHA256SUMS.txt", "browser_download_url": format!("{files}/SHA256SUMS.txt") },
        ],
    }))
    .unwrap();
    let installed = root.join("KChess.AppImage");
    std::fs::write(&installed, &old).unwrap();
    let install = Install {
        package: Package::AppImage,
        path: installed.clone(),
    };
    let update = |install: Option<Install>, run: &str| {
        let (progress, _heard) = futures::channel::mpsc::unbounded();
        let asset = release.assets[0].clone();
        block_on(super::fetch_update(
            release.clone(),
            asset,
            Package::AppImage,
            install,
            "2026.11.0".into(),
            root.join(run).join("kept"),
            root.join(run).join("work"),
            progress,
            None,
        ))
        .map(|staged| staged.path)
    };

    let staged = update(Some(install.clone()), "patched").unwrap();
    assert_eq!(std::fs::read(&staged).unwrap(), new);
    assert_eq!(
        asked.load(SeqCst),
        0,
        "the whole package was not downloaded"
    );

    // The installed AppImage changed since it was installed: the patch cannot start from it.
    std::fs::write(&installed, b"not the release's AppImage").unwrap();
    let staged = update(Some(install), "changed").unwrap();
    assert_eq!(std::fs::read(&staged).unwrap(), new);
    assert_eq!(asked.load(SeqCst), 1, "the whole package instead");

    // A build that is not installed has no files to start from.
    let staged = update(None, "uninstalled").unwrap();
    assert_eq!(std::fs::read(&staged).unwrap(), new);
    assert_eq!(asked.load(SeqCst), 2);
    let _ = std::fs::remove_dir_all(&root);
}

/// A patch is offered only for the package this app updates from, from its own version, and
/// only while it is the smaller download.
#[test]
fn a_patch_is_used_only_when_it_is_the_smaller_download() {
    let release = |patch_size: u64, from: &str| -> Release {
        let name = asset_name("2026.11.1", Package::Deb).unwrap();
        let patch = super::patch::asset_name(&name, from).unwrap();
        serde_json::from_value(serde_json::json!({
            "tag_name": "v2026.11.1",
            "assets": [
                { "name": name, "browser_download_url": "x", "size": 1000 },
                { "name": patch, "browser_download_url": "y", "size": patch_size },
            ],
        }))
        .unwrap()
    };
    let found = super::patch_asset(&release(100, "2026.11.0"), Package::Deb, "2026.11.0");
    // The package's name carries this machine's architecture (arm64 on Apple Silicon).
    let package = asset_name("2026.11.1", Package::Deb).unwrap();
    assert_eq!(
        found.map(|asset| asset.name),
        super::patch::asset_name(&package, "2026.11.0")
    );
    assert!(package.starts_with("KChess-2026.11.1-linux-"));
    assert!(super::patch_asset(&release(1000, "2026.11.0"), Package::Deb, "2026.11.0").is_none());
    assert!(super::patch_asset(&release(100, "2026.10.9"), Package::Deb, "2026.11.0").is_none());
    assert!(
        super::patch_asset(&release(100, "2026.11.0"), Package::AppImage, "2026.11.0").is_none()
    );
}

/// What a patch makes is staged as the whole package's download is, for each kind of package.
#[test]
fn a_patch_is_staged_as_its_package_installs() {
    use super::patch::{Patch, rebuild};
    use kchess_delta::UPDATE_EXE;
    let root = scratch("patch-kinds");
    let app = noise(7, 50_000);
    let mut app_next = app.clone();
    app_next[100..105].copy_from_slice(b"newer");
    let mut old = kchess_delta::Tree::new();
    old.insert("bin/app", file_node(&app, true));
    old.insert("engine", file_node(&noise(8, 40_000), true));
    let mut new = old.clone();
    new.insert("bin/app", file_node(&app_next, true));
    new.insert("notes.txt", file_node(b"odd", false));
    let installed = root.join("installed");
    for (path, node) in old.iter() {
        if let kchess_delta::Node::File { data, .. } = node {
            std::fs::create_dir_all(installed.join(path).parent().unwrap()).unwrap();
            std::fs::write(installed.join(path), data).unwrap();
        }
    }
    let extras = vec![
        (
            "control.tar.gz".to_string(),
            b"the control archive".to_vec(),
        ),
        (
            kchess_delta::WINDOWS_INSTALLER.to_string(),
            b"MZ installer".to_vec(),
        ),
    ];
    let delta = root.join("update.delta");
    std::fs::write(&delta, patch_between(&old, &new, &extras)).unwrap();
    let staged = |package: Package, work: &str| {
        rebuild(
            &Patch {
                delta: &delta,
                package,
                install: &installed,
                root: &installed,
                current: "2026.11.0",
                version: "2026.11.1",
                deb: "KChess-2026.11.1-linux-amd64.deb",
            },
            &root.join(work),
        )
    };

    let bundle = staged(Package::MacZip, "mac").unwrap();
    assert!(bundle.ends_with("patched/KChess.app"));
    assert_eq!(std::fs::read(bundle.join("bin/app")).unwrap(), app_next);

    let installer = staged(Package::WindowsInstaller, "windows").unwrap();
    assert_eq!(installer.file_name().unwrap(), UPDATE_EXE);
    assert_eq!(std::fs::read(&installer).unwrap(), b"MZ installer");
    let beside = installer.with_file_name("files");
    assert_eq!(std::fs::read(beside.join("notes.txt")).unwrap(), b"odd");
    assert_eq!(
        std::fs::read(beside.join("engine")).unwrap(),
        noise(8, 40_000)
    );

    // The .deb: dpkg's three members, the release's control archive, the files with their modes.
    let deb = staged(Package::Deb, "deb").unwrap();
    assert!(deb.ends_with("KChess-2026.11.1-linux-amd64.deb"));
    let bytes = std::fs::read(&deb).unwrap();
    assert!(bytes.starts_with(
        b"!<arch>\ndebian-binary   0           0     0     100644  4         `\n2.0\n"
    ));
    let control_at = bytes
        .windows(14)
        .position(|w| w == b"control.tar.gz")
        .unwrap();
    assert!(bytes[control_at..].starts_with(
        b"control.tar.gz  0           0     0     100644  19        `\nthe control archive\n"
    ));
    let data_at = bytes.windows(8).position(|w| w == b"data.tar").unwrap() + 60;
    let mut archive = tar::Archive::new(&bytes[data_at..]);
    let listed: Vec<(String, u32, Vec<u8>)> = archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().to_string();
            let mode = entry.header().mode().unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (path, mode, data)
        })
        .collect();
    let names: Vec<(&str, u32)> = listed
        .iter()
        .map(|(path, mode, _)| (path.as_str(), *mode))
        .collect();
    assert_eq!(
        names,
        [
            ("bin/", 0o755),
            ("bin/app", 0o755),
            ("engine", 0o755),
            ("notes.txt", 0o644)
        ]
    );
    assert_eq!(listed[1].2, app_next);
    assert!(
        !deb.with_extension("data.tar").exists(),
        "the data archive is in the .deb"
    );

    let appimage = root.join("appimage.delta");
    let mut one = kchess_delta::Tree::new();
    one.insert(kchess_delta::APPIMAGE, file_node(&app, true));
    let mut next = kchess_delta::Tree::new();
    next.insert(kchess_delta::APPIMAGE, file_node(&app_next, true));
    std::fs::write(&appimage, patch_between(&one, &next, &[])).unwrap();
    let image = rebuild(
        &Patch {
            delta: &appimage,
            package: Package::AppImage,
            install: &installed.join("bin/app"),
            root: Path::new("/"),
            current: "2026.11.0",
            version: "2026.11.1",
            deb: "",
        },
        &root.join("appimage"),
    )
    .unwrap();
    assert_eq!(std::fs::read(&image).unwrap(), app_next);

    // A patch for another pair of versions is not used.
    let refused = rebuild(
        &Patch {
            delta: &delta,
            package: Package::MacZip,
            install: &installed,
            root: &installed,
            current: "2026.10.9",
            version: "2026.11.1",
            deb: "",
        },
        &root.join("other"),
    );
    assert_eq!(
        refused,
        Err("The update patch is from 2026.11.0 to 2026.11.1, not 2026.10.9 to 2026.11.1".into())
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Each try or resume waits twice as long as the one before.
#[test]
fn tries_wait_twice_as_long_each_time() {
    use super::{RESUME_AFTER, backoff};
    assert_eq!(backoff(1), RESUME_AFTER);
    assert_eq!(backoff(2), RESUME_AFTER * 2);
    assert_eq!(backoff(3), RESUME_AFTER * 4);
    assert_eq!(backoff(0), RESUME_AFTER);
}

/// **Download** on an offered update starts it: here, a build with no download folder says so
/// rather than leaving the button doing nothing.
#[gpui_kit::test]
fn download_starts_the_offered_update(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let package = Package::for_platform().unwrap();
    let name = asset_name("2026.11.9", package).unwrap();
    let release: Release = serde_json::from_value(serde_json::json!({
        "tag_name": "v2026.11.9",
        "assets": [{ "name": name, "browser_download_url": "http://127.0.0.1:9/pkg", "size": 1 }],
    }))
    .unwrap();
    let (phase, error) = app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.workspace = None;
            updates.release = Some(release);
            updates.phase = Phase::Available;
            updates.download(cx);
            (updates.phase, updates.error.clone())
        })
    });
    assert_eq!(phase, Phase::Error);
    assert_eq!(
        error.as_deref(),
        Some("KChess has no private folder to download the update to")
    );
}

/// A release offering `version` for this platform's package, as the feed answers it.
fn release_json(version: &str) -> serde_json::Value {
    let package = Package::for_platform().unwrap();
    let name = asset_name(version, package).unwrap();
    serde_json::json!({
        "tag_name": format!("v{version}"),
        "assets": [{ "name": name, "browser_download_url": "http://127.0.0.1:9/pkg", "size": 1 }],
    })
}

/// A release offering `version` for this platform's package.
fn release_of(version: &str) -> Release {
    serde_json::from_value(release_json(version)).unwrap()
}

/// After an install failed, its download was kept; a check that then found a newer release
/// offered it, while quitting still installed the old download.
#[gpui_kit::test]
fn a_newer_release_replaces_a_download_whose_install_failed(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let (version, phase, staged) = app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            // The running app, older than both releases whatever this build's version is.
            updates.current = "2026.11.0".into();
            updates.version = Some("2026.11.8".into());
            updates.staged = Some(std::path::PathBuf::from("/nonexistent/KChess-2026.11.8"));
            updates.phase = Phase::Error;
            updates.found(release_of("2026.11.9"), cx);
            (
                updates.version.clone(),
                updates.phase,
                updates.staged.clone(),
            )
        })
    });
    // Offered, and its download started (`updates_download_once_found`), not the old one ready.
    assert_eq!(version.as_deref(), Some("2026.11.9"));
    assert_ne!(phase, Phase::Downloaded);
    assert_eq!(staged, None);
}

/// The same release found again after a failed install is ready to install, not downloaded
/// again; retrying then installs it.
#[gpui_kit::test]
fn a_failed_install_is_retried_from_its_download(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let (retries, phase, staged) = app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            // The running app, older than the release whatever this build's version is.
            updates.current = "2026.11.0".into();
            updates.version = Some("2026.11.9".into());
            updates.staged = Some(std::path::PathBuf::from("/nonexistent/KChess-2026.11.9"));
            updates.phase = Phase::Error;
            let retries = updates.retries_install();
            updates.found(release_of("2026.11.9"), cx);
            (retries, updates.phase, updates.staged.is_some())
        })
    });
    assert!(retries);
    assert_eq!(phase, Phase::Downloaded);
    assert!(staged);
}

/// What `download` says in a build with no download folder, as the tests' app is: proof that a
/// download started.
const NO_FOLDER: &str = "KChess has no private folder to download the update to";

/// The tests' app checking `feed` as an older KChess, with nowhere to download to.
fn checking(app: &mut crate::e2e::Harness, feed: String) -> gpui_kit::Entity<super::Updates> {
    let updates = app.with_window(|_, cx| cx.global::<super::UpdatesHandle>().0.clone());
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.feed = Some(feed);
            updates.workspace = None;
            updates.current = "2026.11.0".into();
            cx.notify();
        });
    });
    updates
}

/// A check at login, before the network was up, failed and was not tried again for six hours,
/// so the update waited for **Download update**. It is now tried again after a minute, then
/// after five and fifteen, and then waits for the six-hourly check.
#[gpui_kit::test]
fn a_failed_check_is_tried_again_soon(cx: &mut gpui_kit::TestAppContext) {
    use super::{CHECK_AGAIN_AFTER, Phase};
    use std::sync::atomic::Ordering::SeqCst;
    let mut app = crate::e2e::Harness::start(cx);
    let release = release_json("2026.11.9").to_string().into_bytes();
    let (feed, asked) = answers(vec![("404 Not Found", Vec::new()), ("200 OK", release)]);
    let updates = checking(&mut app, feed);
    app.cx
        .update(|cx| updates.update(cx, |updates, cx| updates.check(cx)));
    app.wait_for("the failed check", |_, cx| {
        updates.read(cx).phase == Phase::Error
    });
    assert_eq!(asked.load(SeqCst), 1);
    app.cx.executor().advance_clock(CHECK_AGAIN_AFTER[0]);
    app.wait_for("the update's download", |_, cx| {
        updates.read(cx).error.as_deref() == Some(NO_FOLDER)
    });
    assert_eq!(asked.load(SeqCst), 2);

    // A feed that keeps failing is asked once after each wait, and then left to the next
    // six-hourly check.
    let (feed, asked) = answers(vec![("404 Not Found", Vec::new())]);
    let updates = checking(&mut app, feed);
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.failed_checks = 0;
            updates.phase = Phase::Idle;
            updates.check(cx);
        })
    });
    for (tries, wait) in CHECK_AGAIN_AFTER.iter().enumerate() {
        app.wait_for("a failed check", |_, cx| {
            updates.read(cx).phase == Phase::Error && asked.load(SeqCst) == tries + 1
        });
        app.cx.executor().advance_clock(*wait);
    }
    app.wait_for("the last failed check", |_, cx| {
        updates.read(cx).phase == Phase::Error && asked.load(SeqCst) == CHECK_AGAIN_AFTER.len() + 1
    });
    app.cx.executor().advance_clock(CHECK_AGAIN_AFTER[2] * 2);
    app.cx.run_until_parked();
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates.phase),
        Phase::Error
    );
    assert_eq!(asked.load(SeqCst), CHECK_AGAIN_AFTER.len() + 1);
}

/// **Check for updates** found the update and left it at **Download update**, although
/// updates download in the background: only an automatic check downloaded.
#[gpui_kit::test]
fn updates_download_once_found(cx: &mut gpui_kit::TestAppContext) {
    let mut app = crate::e2e::Harness::start(cx);
    let release = release_json("2026.11.9").to_string().into_bytes();
    let (feed, _) = answers(vec![("200 OK", release)]);
    let updates = checking(&mut app, feed);
    app.open_settings("Updates");
    app.click("update-check");
    app.wait_for("the update's download", |_, cx| {
        updates.read(cx).error.as_deref() == Some(NO_FOLDER)
    });
}

/// Turning on background downloads while an update waits for **Download update** starts its
/// download; another setting changed meanwhile does not.
///
/// The update is found by the automatic check that the first settings change starts. The test
/// used to hand it to `found` while that check was still asking an unreachable feed, and the
/// check's late failure replaced **Download update** with an error (Stress, 2026-11-22).
#[gpui_kit::test]
fn turning_on_background_downloads_downloads_the_waiting_update(cx: &mut gpui_kit::TestAppContext) {
    use super::Phase;
    let mut app = crate::e2e::Harness::start(cx);
    let release = release_json("2026.11.9").to_string().into_bytes();
    let (feed, _) = answers(vec![("200 OK", release)]);
    let updates = checking(&mut app, feed);
    let set = |app: &mut crate::e2e::Harness,
               change: fn(&mut kchess_contracts::types::Settings)| {
        app.cx.update(|cx| crate::settings::change(cx, change));
        app.cx.run_until_parked();
    };
    set(&mut app, |settings| {
        settings.frontend.update_auto_download = false
    });
    app.wait_for("the check's answer", |_, cx| {
        updates.read(cx).phase != Phase::Checking
    });
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates.phase),
        Phase::Available
    );
    set(&mut app, |settings| {
        settings.frontend.sound_enabled = !settings.frontend.sound_enabled
    });
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates.phase),
        Phase::Available
    );
    set(&mut app, |settings| {
        settings.frontend.update_auto_download = true
    });
    assert_eq!(
        updates
            .read_with(&app.cx, |updates, _| updates.error.clone())
            .as_deref(),
        Some(NO_FOLDER)
    );
}

/// Restart and install first shows what the update brings, from its release's notes and those
/// of the releases it skips, newest first; Cancel leaves it; installing marks the notes read, so
/// the restart does not show them again; and once the box turns the notes off, restarting asks
/// plainly.
#[gpui_kit::test]
fn restarting_shows_what_the_update_brings_first(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let mut json = release_json("2026.11.9");
    json["published_at"] = "2026-11-22T10:00:00Z".into();
    json["body"] = "Faster boards.\n\n### Added\n\n- You can flip the board with F.\n\n\
        ### Fixed\n\n- Clocks no longer skip.\n"
        .into();
    let release: Release = serde_json::from_value(json).unwrap();
    let mut earlier = release_json("2026.11.5");
    earlier["body"] = "Quieter clocks.\n\n### Fixed\n\n- The clock ticks softly.\n".into();
    let earlier: Release = serde_json::from_value(earlier).unwrap();
    app.with_window(|_, cx| {
        // The notes last read were this app's, older than the update.
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::WhatsNewSeen(Some("2026.11.0".to_string())),
        );
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.current = "2026.11.0".into();
            updates.version = Some("2026.11.9".into());
            updates.release = Some(release);
            updates.skipped = Some(("2026.11.9".into(), vec![earlier]));
            updates.phase = Phase::Downloaded;
            cx.notify();
        });
    });
    let notes = app.with_window(|_, cx| cx.global::<UpdatesHandle>().0.read(cx).notes());
    assert_eq!(
        notes
            .iter()
            .map(|notes| notes.version.as_str())
            .collect::<Vec<_>>(),
        ["2026.11.9", "2026.11.5"]
    );
    assert_eq!(notes[0].date.as_deref(), Some("2026-11-22"));
    assert_eq!(notes[0].items.len(), 2);

    app.open_settings("Updates");
    app.click("update-install");
    assert_eq!(
        app.find(("whats-new-release", 0usize)).label(),
        Some("KChess 2026.11.9")
    );
    assert_eq!(
        app.find(("whats-new-summary", 0usize)).label(),
        Some("Faster boards.")
    );
    assert_eq!(
        app.find(("whats-new-release", 1usize)).label(),
        Some("KChess 2026.11.5")
    );
    app.click("whats-new-cancel");
    app.wait_gone("whats-new");
    assert_eq!(
        app.with_window(|_, cx| cx.global::<UpdatesHandle>().0.read(cx).phase),
        Phase::Downloaded,
        "Cancel leaves the update ready"
    );
    let seen = |app: &mut crate::e2e::Harness| -> Option<String> {
        app.cx
            .update(|cx| crate::prefs::get(cx).whats_new_seen.clone())
    };
    assert_ne!(
        seen(&mut app).as_deref(),
        Some("2026.11.9"),
        "Cancel reads nothing"
    );

    app.click("update-install");
    app.click("whats-new-install");
    app.wait_gone("whats-new");
    assert_eq!(
        seen(&mut app).as_deref(),
        Some("2026.11.9"),
        "the notes read before installing are not shown after the restart"
    );
    app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.phase = Phase::Downloaded;
            cx.notify();
        });
    });

    app.click("update-install");
    app.click("whats-new-skip");
    app.wait_for_saved("updateShowNotes", serde_json::json!(false));
    app.click("whats-new-cancel");
    app.wait_gone("whats-new");
    app.click("update-install");
    app.find("ok");
    assert!(
        !app.shows("whats-new"),
        "the notes stay off: the plain question"
    );
}

/// The releases an update skips are the published ones after this app's and before the update's,
/// newest first, whatever order the feed lists them in.
#[test]
fn the_skipped_releases_lie_between_this_app_and_the_update() {
    let release = |version: &str, draft: bool, prerelease: bool| -> Release {
        let mut json = release_json(version);
        json["draft"] = draft.into();
        json["prerelease"] = prerelease.into();
        serde_json::from_value(json).unwrap()
    };
    let listed = vec![
        release("2026.11.9", false, false),
        release("2026.11.5", false, false),
        release("2026.11.10", false, true),
        release("2026.11.8", true, false),
        release("2026.11.7", false, false),
        release("2026.11.2", false, false),
        release("2026.11.0", false, false),
    ];
    let versions = |releases: Vec<Release>| -> Vec<String> {
        releases
            .into_iter()
            .map(|release| release.tag_name)
            .collect()
    };
    assert_eq!(
        versions(super::skipped(listed.clone(), "2026.11.2", "2026.11.9")),
        ["v2026.11.7", "v2026.11.5"]
    );
    assert!(super::skipped(listed.clone(), "2026.11.7", "2026.11.9").is_empty());
    assert!(super::skipped(listed, "unknown", "2026.11.9").is_empty());
}

/// Once the update is downloaded, the notes of the releases it skips are asked for once, from
/// the feed's recent releases.
#[gpui_kit::test]
fn the_skipped_releases_notes_are_fetched_once(cx: &mut gpui_kit::TestAppContext) {
    use std::sync::atomic::Ordering::SeqCst;
    let mut app = crate::e2e::Harness::start(cx);
    let mut skipped = release_json("2026.11.5");
    skipped["body"] = "Quieter clocks.\n".into();
    let list = serde_json::json!([
        release_json("2026.11.9"),
        skipped,
        release_json("2026.11.0")
    ]);
    let (feed, asked) = answers(vec![("200 OK", list.to_string().into_bytes())]);
    let updates = checking(&mut app, feed);
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.version = Some("2026.11.9".into());
            updates.release = Some(release_of("2026.11.9"));
            updates.fetch_skipped(cx);
        })
    });
    app.wait_for("the skipped releases", |_, cx| {
        updates.read(cx).skipped.is_some()
    });
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates
            .notes()
            .into_iter()
            .map(|notes| notes.version)
            .collect::<Vec<_>>()),
        ["2026.11.5"],
        "the update's own release has no notes here"
    );
    app.cx
        .update(|cx| updates.update(cx, |updates, cx| updates.fetch_skipped(cx)));
    app.cx.run_until_parked();
    assert_eq!(asked.load(SeqCst), 1, "asked once for each update");
}
