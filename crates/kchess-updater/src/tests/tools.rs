//! What the updater makes of the programs it runs (`codesign`, PowerShell, `ditto`, `pkexec`,
//! the installer and the shell that reopens the app), read from fixtures of their output and
//! run as stand-ins, so every platform's path runs on any.

use super::super::{
    Install, InstallLock, Package, Signer, Tools, authenticode, codesign_details, codesign_verify,
    copy_tree, deb_helper, detect, developer_requirement, downloads_in, http, installed,
    installed_files, installer_command, last_install_error, meets_requirement, receive_all, recent,
    signer, swap_file, tidy,
};
use super::{block_on, processes, scratch, serve};
use std::path::{Path, PathBuf};

/// `codesign --display --verbose=2` of a Developer ID build, as macOS prints it on stderr.
const DEVELOPER_ID: &str = "Executable=/Applications/KChess.app/Contents/MacOS/KChess
Identifier=com.kchess.app
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20500 size=51297 flags=0x10000(runtime) hashes=1592+7 location=embedded
Signature size=9046
Authority=Developer ID Application: Ketan Singrole (TEAM123456)
Authority=Developer ID Certification Authority
Authority=Apple Root CA
Timestamp=27 Nov 2026 at 10:02:11
Info.plist entries=24
TeamIdentifier=TEAM123456
Runtime Version=15.0.0
Sealed Resources version=2 rules=13 files=118
Internal requirements count=1 size=212
";

/// The same of an ad hoc build (a local `cargo xtask package` without credentials).
const AD_HOC: &str = "Executable=/Applications/KChess.app/Contents/MacOS/KChess
Identifier=com.kchess.app
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20400 size=51233 flags=0x2(adhoc) hashes=1592+7 location=embedded
Signature=adhoc
Info.plist entries=24
TeamIdentifier=not set
Sealed Resources version=2 rules=13 files=118
Internal requirements count=0 size=12
";

#[test]
fn codesign_names_the_team_and_the_app() {
    assert_eq!(
        codesign_details(DEVELOPER_ID),
        Signer {
            valid: false,
            identity: Some("TEAM123456".into()),
            app: Some("com.kchess.app".into()),
        }
    );
    assert_eq!(
        codesign_details(AD_HOC),
        Signer {
            valid: false,
            identity: None,
            app: Some("com.kchess.app".into()),
        },
        "an ad hoc signature has no team"
    );
    assert_eq!(
        codesign_details("/Applications/KChess.app: code object is not signed at all\n"),
        Signer::default()
    );
}

#[test]
fn authenticode_is_valid_only_when_powershell_says_so() {
    assert_eq!(
        authenticode("Valid\r\nCN=Ketan Singrole, O=Ketan Singrole, C=GB\r\n"),
        Signer {
            valid: true,
            identity: Some("CN=Ketan Singrole, O=Ketan Singrole, C=GB".into()),
            app: None,
        }
    );
    // A broken signature names no signer, though its certificate is still there to read.
    assert_eq!(
        authenticode("HashMismatch\r\nCN=Ketan Singrole\r\n"),
        Signer::default()
    );
    assert_eq!(authenticode("NotSigned\r\n\r\n"), Signer::default());
    assert_eq!(
        authenticode(""),
        Signer::default(),
        "PowerShell did not run"
    );
}

/// The Developer ID requirement goes before the bundle: `codesign` reads its options up to the
/// first path, so one after it was taken for a second bundle.
#[test]
fn codesign_is_given_its_options_before_the_bundle() {
    let tools = Tools::system();
    let bundle = Path::new("/Applications/KChess.app");
    let requirement = developer_requirement("com.kchess.app", "TEAM123456");
    let verify = codesign_verify(&tools, bundle, Some(&requirement));
    assert_eq!(verify.get_program(), "codesign");
    let args: Vec<_> = verify.get_args().collect();
    assert_eq!(
        args,
        [
            "--verify",
            "--deep",
            "--strict",
            "-R",
            requirement.as_str(),
            "/Applications/KChess.app"
        ]
    );
}

/// A file a test runs as a program: `body` after a shell line.
#[cfg(unix)]
fn script(path: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_path_buf()
}

/// The id of a process that has exited, for a reopened app to find gone at once.
#[cfg(unix)]
fn gone() -> u32 {
    let mut done = std::process::Command::new("true").spawn().unwrap();
    let id = done.id();
    done.wait().unwrap();
    id
}

/// Wait until `path` exists, as a program started in the background writes it. A stand-in that
/// writes what it was given writes it beside and renames it in, so it appears whole: a file
/// read as soon as `echo` made it was once still empty (CI, 2026-12-05).
#[cfg(all(unix, not(target_os = "macos")))]
fn appears(path: &Path) -> bool {
    let started = std::time::Instant::now();
    while !path.exists() {
        if started.elapsed() > std::time::Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

/// Tools whose programs are `folder`'s stand-ins, and a reopened app waits for no one.
#[cfg(unix)]
fn stand_ins(folder: &Path) -> Tools {
    Tools {
        codesign: folder.join("codesign").into(),
        powershell: folder.join("powershell").into(),
        ditto: folder.join("ditto").into(),
        elevate: folder.join("pkexec").into(),
        after: gone(),
    }
}

/// A macOS update is held to the running app's signature as `codesign` reports it: a bundle
/// that claims the developer's team without Apple's chain is refused.
#[cfg(unix)]
#[test]
fn a_bundle_is_signed_as_codesign_says() {
    use super::super::signed_as_running;
    let _processes = processes();
    let folder = scratch("codesign-stand-in");
    let tools = stand_ins(&folder);
    // Valid unless tampered with; the developer's team for bundles named `developer`, which only
    // `real-developer` holds through Apple's chain (`-R`).
    script(
        &folder.join("codesign"),
        &format!(
            r#"echo "$@" >> '{log}'
for last; do :; done
case "$1" in
--verify)
  case "$last" in *tampered*) exit 1;; esac
  [ "$4" != "-R" ] && exit 0
  case "$last" in *real-developer*) exit 0;; *) exit 1;; esac;;
--display)
  case "$last" in
  *developer*) printf 'Identifier=com.kchess.app\nTeamIdentifier=TEAM123456\n' >&2;;
  *) printf 'Identifier=com.kchess.app\nTeamIdentifier=not set\n' >&2;;
  esac;;
esac"#,
            log = folder.join("asked").display()
        ),
    );
    let bundle = |name: &str| folder.join(format!("{name}.app"));
    let read = signer(&tools, Package::MacZip, &bundle("real-developer"));
    assert_eq!(
        read,
        Signer {
            valid: true,
            identity: Some("TEAM123456".into()),
            app: Some("com.kchess.app".into()),
        }
    );
    assert!(!signer(&tools, Package::MacZip, &bundle("tampered")).valid);

    let install = Install {
        package: Package::MacZip,
        path: bundle("real-developer"),
    };
    let update = |name: &str| signed_as_running(&tools, Package::MacZip, &install, &bundle(name));
    assert_eq!(update("real-developer-update"), Ok(()));
    assert_eq!(
        update("forged-developer"),
        Err("The update is not signed by KChess's developer".into()),
        "the team claimed, without Apple's chain"
    );
    assert_eq!(
        update("ad-hoc"),
        Err("The update is not signed by KChess's developer".into())
    );
    assert_eq!(
        update("tampered-developer"),
        Err("The update's signature is not valid".into())
    );
    // An ad hoc app takes a valid build of itself and never asks for Apple's chain.
    let ad_hoc = Install {
        package: Package::MacZip,
        path: bundle("ad-hoc"),
    };
    assert_eq!(
        signed_as_running(&tools, Package::MacZip, &ad_hoc, &bundle("ad-hoc-update")),
        Ok(())
    );
    let asked = std::fs::read_to_string(folder.join("asked")).unwrap();
    assert!(
        asked.contains(&format!(
            "--verify --deep --strict -R {} {}",
            developer_requirement("com.kchess.app", "TEAM123456"),
            bundle("forged-developer").display()
        )),
        "{asked}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// A Windows update is read through PowerShell, the program's path in the environment and never
/// in the script; the running app's own program is what it must match.
#[cfg(unix)]
#[test]
fn a_windows_program_is_signed_as_powershell_says() {
    use super::super::running_signer;
    let _processes = processes();
    let folder = scratch("powershell-stand-in");
    let tools = stand_ins(&folder);
    script(
        &folder.join("powershell"),
        &format!(
            r#"echo "$@" > '{args}.part' && mv '{args}.part' '{args}'
case "$KCHESS_SIGNED" in
*signed*) printf 'Valid\r\nCN=Ketan Singrole\r\n';;
*) printf 'NotSigned\r\n\r\n';;
esac"#,
            args = folder.join("args").display()
        ),
    );
    let program = folder.join("signed/KChess.exe");
    assert_eq!(
        signer(&tools, Package::WindowsInstaller, &program),
        Signer {
            valid: true,
            identity: Some("CN=Ketan Singrole".into()),
            app: None,
        }
    );
    let args = std::fs::read_to_string(folder.join("args")).unwrap();
    assert!(!args.contains("KChess.exe"), "{args}");
    assert!(
        args.starts_with("-NoProfile -NonInteractive -Command"),
        "{args}"
    );

    let install = Install {
        package: Package::WindowsInstaller,
        path: folder.join("Programs/KChess"),
    };
    let running = running_signer(&tools, &install, Some(&program));
    assert!(running.valid);
    assert_eq!(
        running_signer(&tools, &install, None),
        Signer::default(),
        "its program unknown: unsigned"
    );
    let unsigned = signer(
        &tools,
        Package::WindowsInstaller,
        &folder.join("KChess.exe"),
    );
    assert_eq!(unsigned, Signer::default());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A tool that is not there vouches for nothing: no valid signature, no signer, no requirement met.
#[test]
fn a_missing_tool_vouches_for_nothing() {
    let _processes = processes();
    let tools = Tools {
        codesign: "/nonexistent/codesign".into(),
        powershell: "/nonexistent/powershell".into(),
        ..Tools::system()
    };
    let path = Path::new("/nonexistent/KChess.app");
    assert_eq!(signer(&tools, Package::MacZip, path), Signer::default());
    assert_eq!(
        signer(&tools, Package::WindowsInstaller, path),
        Signer::default()
    );
    assert_eq!(signer(&tools, Package::AppImage, path), Signer::default());
    assert!(!meets_requirement(&tools, path, "=anchor apple generic"));
}

#[cfg(unix)]
#[test]
fn a_macos_update_is_unpacked_to_its_app() {
    use super::super::unpack;
    let _processes = processes();
    let folder = scratch("unpack");
    let tools = stand_ins(&folder);
    // `ditto -x -k ARCHIVE FOLDER`: the bundle the zip holds, nothing from an empty one, and a
    // failure for a damaged one.
    script(
        &folder.join("ditto"),
        r#"[ "$1 $2" = "-x -k" ] || exit 2
case "$3" in
*damaged*) exit 1;;
*empty*) ;;
*) mkdir -p "$4/KChess.app/Contents"; : > "$4/readme.txt";;
esac"#,
    );
    let work = folder.join("work");
    // A bundle left from an earlier unpack goes first.
    std::fs::create_dir_all(work.join("app/Old.app")).unwrap();
    assert_eq!(
        unpack(&tools, &folder.join("KChess.zip"), &work),
        Ok(work.join("app/KChess.app"))
    );
    assert!(!work.join("app/Old.app").exists());
    assert_eq!(
        unpack(&tools, &folder.join("empty.zip"), &work),
        Err("The update holds no app".into())
    );
    assert_eq!(
        unpack(&tools, &folder.join("damaged.zip"), &work),
        Err("The update could not be unpacked".into())
    );
    // Nowhere to unpack it: the work folder is a file.
    std::fs::write(folder.join("file"), "").unwrap();
    assert!(unpack(&tools, &folder.join("KChess.zip"), &folder.join("file")).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

/// The Windows installer runs silently as an update, reopening the app only on a restart.
#[test]
fn the_installer_runs_silently_as_an_update() {
    let staged = Path::new("/downloads/KChess-2026.11.1-win-x64.exe");
    let args = |reopen| -> Vec<String> {
        installer_command(staged, reopen)
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(installer_command(staged, true).get_program(), staged);
    assert_eq!(args(false), ["--updated", "/S"]);
    assert_eq!(args(true), ["--updated", "/S", "--force-run"]);
}

/// The reopened app waits for the process that asked for it; it starts once that one is gone.
/// (On macOS `open -n` would open the stand-in in another app.)
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn the_app_reopens_once_the_old_one_has_gone() {
    use super::super::reopen_command;
    let _processes = processes();
    let folder = scratch("reopen");
    let opened = folder.join("opened");
    let app = script(
        &folder.join("KChess.AppImage"),
        &format!(
            "echo \"$@\" > '{0}.part' && mv '{0}.part' '{0}'",
            opened.display()
        ),
    );
    let mut waiting = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let mut shell = reopen_command(&app, waiting.id()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!opened.exists(), "not while the old app runs");
    waiting.kill().unwrap();
    waiting.wait().unwrap();
    assert!(shell.wait().unwrap().success());
    assert!(opened.exists(), "opened once the old app had gone");
    let _ = std::fs::remove_dir_all(&folder);
}

/// Each package's update goes in through its own installer, with its outcome: the installer on
/// Windows holds the installation until it ends; the package manager's refusal, or no way to ask
/// for permission, is the person's to see; the AppImage and the .deb reopen once installed.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn each_package_is_installed_its_own_way() {
    use super::super::apply_with;
    let _processes = processes();
    let folder = scratch("apply");
    let tools = stand_ins(&folder);
    let root = downloads_in(&folder.join("cache")).unwrap();

    // Windows: the installer, given the installation's lock, outlives this call.
    let install = Install {
        package: Package::WindowsInstaller,
        path: folder.join("Programs/KChess"),
    };
    let (args, release) = (folder.join("installer-args"), folder.join("release"));
    let installer = script(
        &folder.join("KChess-2026.11.1-win-x64.exe"),
        &format!(
            r#"exec 9<&0 0</dev/null; echo "$@" > '{args}.part' && mv '{args}.part' '{args}'
while [ ! -e '{release}' ]; do sleep 0.02; done"#,
            args = args.display(),
            release = release.display()
        ),
    );
    let lock = InstallLock::take(&root, &install.path).unwrap();
    apply_with(&tools, &installer, &install, &lock, true).unwrap();
    drop(lock);
    assert!(appears(&args));
    assert_eq!(
        std::fs::read_to_string(&args).unwrap(),
        "--updated /S --force-run\n"
    );
    assert!(
        InstallLock::take(&root, &install.path).is_err(),
        "the installer holds the installation"
    );
    std::fs::write(&release, "").unwrap();
    super::wait_unlocked(&root, &install.path);
    let lock = InstallLock::take(&root, &install.path).unwrap();
    let gone = apply_with(&tools, &folder.join("gone.exe"), &install, &lock, false);
    assert!(
        gone.as_ref()
            .is_err_and(|cause| cause.starts_with("The installer could not start (")),
        "{gone:?}"
    );
    drop(lock);

    // The .deb: the package manager with permission, then the app reopens.
    let opened = folder.join("opened");
    let deb = Install {
        package: Package::Deb,
        path: script(
            &folder.join("opt/KChess/kchess"),
            &format!(": > '{}'", opened.display()),
        ),
    };
    let staged = folder.join("KChess.deb");
    std::fs::write(&staged, "deb").unwrap();
    let asked = folder.join("asked");
    script(
        &folder.join("pkexec"),
        &format!(
            r#"echo "$@" > '{asked}.part' && mv '{asked}.part' '{asked}'
case "$3" in *refused*) exit 1;; esac"#,
            asked = asked.display()
        ),
    );
    let lock = InstallLock::take(&root, &deb.path).unwrap();
    apply_with(&tools, &staged, &deb, &lock, true).unwrap();
    assert_eq!(
        std::fs::read_to_string(&asked).unwrap(),
        format!("dpkg -i {}\n", staged.display())
    );
    assert!(appears(&opened), "reopened");
    assert_eq!(
        apply_with(&tools, &folder.join("refused.deb"), &deb, &lock, false),
        Err("The update was not installed".into())
    );
    let no_permission = Tools {
        elevate: "/nonexistent/pkexec".into(),
        ..stand_ins(&folder)
    };
    assert_eq!(
        apply_with(&no_permission, &staged, &deb, &lock, false),
        Err(
            "KChess could not ask for permission to install. Install the .deb with your \
             package manager."
                .into()
        )
    );
    drop(lock);

    // The AppImage: the new file in the old one's place, which is what reopens.
    let reopened = folder.join("reopened");
    let appimage = Install {
        package: Package::AppImage,
        path: script(&folder.join("KChess.AppImage"), "exit 0"),
    };
    let new = script(
        &folder.join("new.AppImage"),
        &format!(": > '{}'", reopened.display()),
    );
    let lock = InstallLock::take(&root, &appimage.path).unwrap();
    apply_with(&tools, &new, &appimage, &lock, true).unwrap();
    assert!(appears(&reopened), "the new AppImage reopened");
    // Not reopened, it runs no program at all: as the app installs one.
    let newer = script(&folder.join("newer.AppImage"), "exit 4");
    super::super::apply(&newer, &appimage, &lock, false).unwrap();
    assert_eq!(
        std::fs::read(&appimage.path).unwrap(),
        std::fs::read(&newer).unwrap()
    );
    drop(lock);

    // A macOS bundle needs a disk that exchanges two paths in one step: elsewhere the installed
    // app stays as it was.
    let bundle = Install {
        package: Package::MacZip,
        path: folder.join("KChess.app"),
    };
    std::fs::create_dir_all(bundle.path.join("Contents")).unwrap();
    std::fs::create_dir_all(folder.join("new.app/Contents")).unwrap();
    let lock = InstallLock::take(&root, &bundle.path).unwrap();
    let replaced = apply_with(&tools, &folder.join("new.app"), &bundle, &lock, true);
    assert!(
        replaced
            .as_ref()
            .is_err_and(|cause| cause.starts_with("KChess could not replace itself")),
        "{replaced:?}"
    );
    assert!(bundle.path.join("Contents").is_dir());
    drop(lock);
    let _ = std::fs::remove_dir_all(&folder);
}

/// On quit the installation stays this app's until it exits, and the .deb goes to the helper
/// that installs it once the app has gone.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn on_quit_the_installation_is_held_until_the_app_exits() {
    use super::super::apply_on_quit_in;
    let _processes = processes();
    let folder = scratch("apply-on-quit");
    let tools = stand_ins(&folder);
    let root = downloads_in(&folder.join("cache")).unwrap();
    let appimage = Install {
        package: Package::AppImage,
        path: script(&folder.join("KChess.AppImage"), "exit 0"),
    };
    let new = script(&folder.join("new.AppImage"), "exit 3");
    apply_on_quit_in(&tools, &root, &new, &appimage, false).unwrap();
    assert_eq!(
        std::fs::read(&appimage.path).unwrap(),
        std::fs::read(&new).unwrap()
    );
    assert!(
        InstallLock::take(&root, &appimage.path).is_err(),
        "held until this process exits"
    );

    let deb = Install {
        package: Package::Deb,
        path: folder.join("opt/KChess/kchess"),
    };
    script(&folder.join("pkexec"), "exit 0");
    let staged = folder.join("KChess.deb");
    std::fs::write(&staged, "deb").unwrap();
    apply_on_quit_in(&tools, &root, &staged, &deb, false).unwrap();
    assert!(!staged.exists(), "the helper's package now");
    let outcome = InstallLock::path(&root, &deb.path).with_extension("outcome");
    assert!(appears(&outcome), "the helper ran once the app had gone");
    assert_eq!(last_install_error(Some(&deb), Some(&root)), None);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A .deb that is not where the app staged it is not handed to a helper.
#[test]
fn a_missing_deb_is_not_handed_over() {
    let folder = scratch("deb-missing");
    let root = downloads_in(&folder.join("cache")).unwrap();
    let install = Install {
        package: Package::Deb,
        path: folder.join("kchess"),
    };
    let lock = InstallLock::take(&root, &install.path).unwrap();
    let handed = deb_helper(
        &root,
        &folder.join("gone.deb"),
        &install,
        &lock,
        0,
        "pkexec".as_ref(),
    );
    assert!(
        handed
            .as_ref()
            .is_err_and(|cause| cause.starts_with("The update could not be installed (")),
        "{:?}",
        handed.map(|_| ())
    );
    assert_eq!(last_install_error(None, Some(&root)), None);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The bridge's folder becomes `KChess.app` only for a macOS bundle that is in it. (On macOS
/// reopening the moved stand-in would ask Finder to open it.)
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn only_a_bundle_in_the_bridge_folder_moves() {
    use super::super::leave_bridge;
    let _processes = processes();
    let folder = scratch("leave-bridge");
    // The moved bundle is a folder of nothing: reopening it runs nothing.
    let tools = stand_ins(&folder);
    let bridge = folder.join(super::BRIDGE_FOLDER);
    std::fs::create_dir_all(bridge.join("Contents")).unwrap();
    let mac = |path: &Path| {
        Some(Install {
            package: Package::MacZip,
            path: path.to_path_buf(),
        })
    };
    assert!(!leave_bridge(&tools, None));
    assert!(!leave_bridge(
        &tools,
        Some(Install {
            package: Package::AppImage,
            path: bridge.clone(),
        })
    ));
    assert!(!leave_bridge(&tools, mac(&folder.join("KChess.app"))));
    assert!(bridge.exists());
    assert!(leave_bridge(&tools, mac(&bridge)));
    assert!(folder.join("KChess.app/Contents").is_dir() && !bridge.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A test build runs from Cargo's `target`, which is no installation.
#[test]
fn a_build_is_not_an_installation() {
    if std::env::var_os("APPIMAGE").is_none() {
        assert_eq!(installed(), None);
        assert_eq!(super::super::install_path(), None);
    }
    assert_eq!(
        detect("freebsd", Path::new("/usr/local/bin/kchess"), None),
        None
    );
}

/// What Settings → Storage measures: the .deb's folder under `/opt`, else the installation.
#[test]
fn an_installation_is_measured_whole() {
    let installed = |package, path: &str| {
        installed_files(Install {
            package,
            path: PathBuf::from(path),
        })
    };
    assert_eq!(
        installed(Package::Deb, "/opt/KChess/kchess"),
        Some(PathBuf::from("/opt/KChess"))
    );
    assert_eq!(
        installed(Package::AppImage, "/home/me/KChess.AppImage"),
        Some(PathBuf::from("/home/me/KChess.AppImage"))
    );
    assert_eq!(
        installed(Package::MacZip, "/Applications/KChess.app"),
        Some(PathBuf::from("/Applications/KChess.app"))
    );
}

#[test]
fn each_platform_updates_from_its_own_package() {
    assert_eq!(Package::for_os("macos"), Some(Package::MacZip));
    assert_eq!(Package::for_os("windows"), Some(Package::WindowsInstaller));
    assert_eq!(Package::for_os("linux"), Some(Package::AppImage));
    assert_eq!(Package::for_os("freebsd"), None);
    assert_eq!(
        Package::for_platform(),
        Package::for_os(std::env::consts::OS)
    );
}

/// The notes of the skipped releases come from the feed's ten most recent, as it lists them.
#[test]
fn the_recent_releases_are_read_from_the_feed() {
    let list = serde_json::json!([
        { "tag_name": "v2026.11.9", "body": "Faster boards." },
        { "tag_name": "v2026.11.5", "draft": true },
    ]);
    let feed = serve(vec![(
        format!("/repos/{}/releases?per_page=10", kchess_delta::REPOSITORY),
        list.to_string().into_bytes(),
    )]);
    let releases = block_on(recent(feed)).unwrap();
    let read: Vec<_> = releases
        .iter()
        .map(|release| (release.tag_name.as_str(), release.draft))
        .collect();
    assert_eq!(read, [("v2026.11.9", false), ("v2026.11.5", true)]);
    assert_eq!(releases[0].body.as_deref(), Some("Faster boards."));

    let nothing = serve(Vec::new());
    assert_eq!(
        block_on(recent(nothing)).err().as_deref(),
        Some("The update server answered 404 Not Found.")
    );
}

/// A download's server: a refusal ends it, a busy server is asked again until the resumes run
/// out, and a range it cannot send starts the package again from nothing.
#[test]
fn a_download_reads_the_servers_answer() {
    use std::sync::atomic::Ordering::SeqCst;
    let folder = scratch("download-answers");
    let package = b"the new KChess".to_vec();
    let fetch = |answers: Vec<(&'static str, Vec<u8>)>, name: &str, carried: &[u8]| {
        let (server, asked) = super::answers(answers);
        let path = folder.join(name);
        std::fs::write(&path, carried).unwrap();
        let received = block_on(async move {
            let client = http()?;
            let mut part = super::super::Part::open(&path, 0).map_err(|cause| cause.to_string())?;
            let (progress, _heard) = futures::channel::mpsc::unbounded();
            receive_all(&client, &format!("{server}/pkg"), &mut part, &progress).await?;
            std::fs::read(&path).map_err(|cause| cause.to_string())
        });
        (received, asked.load(SeqCst))
    };
    assert_eq!(
        fetch(vec![("404 Not Found", Vec::new())], "refused", b""),
        (Err("Could not download the update".into()), 1)
    );
    assert_eq!(
        fetch(vec![("503 Service Unavailable", Vec::new())], "busy", b""),
        (
            Err("Could not download the update".into()),
            1 + super::super::RESUMES as usize
        )
    );
    assert_eq!(
        fetch(
            vec![
                ("416 Range Not Satisfiable", Vec::new()),
                ("200 OK", package.clone())
            ],
            "unranged",
            b"not this package's beginning"
        ),
        (Ok(package), 2)
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// What is left of a failed swap or replacement goes, and the installed app stays.
#[test]
fn a_failed_swap_leaves_nothing_beside_the_app() {
    let folder = scratch("failed-swap");
    // An AppImage path that is a folder with something in it cannot be renamed over.
    let installed = folder.join("KChess.AppImage");
    std::fs::create_dir_all(installed.join("inside")).unwrap();
    let staged = folder.join("new.AppImage");
    std::fs::write(&staged, "new").unwrap();
    let swapped = swap_file(&staged, &installed);
    assert!(
        swapped
            .as_ref()
            .is_err_and(|cause| cause.starts_with("The update could not be installed (")),
        "{swapped:?}"
    );
    assert!(!super::super::incoming(&installed).exists());
    assert!(installed.join("inside").is_dir());

    // A bundle that is not there to move is not copied either.
    let bundle = folder.join("KChess.app");
    let replaced = super::super::replace_by(&folder.join("gone.app"), &bundle, |_, _| Ok(()));
    assert!(
        replaced
            .as_ref()
            .is_err_and(|cause| cause.starts_with("The update could not be installed (")),
        "{replaced:?}"
    );
    assert!(!super::super::incoming(&bundle).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A bundle on another disk is copied whole, folders and all.
#[test]
fn a_tree_is_copied_whole() {
    let folder = scratch("copy-tree");
    let from = folder.join("KChess.app");
    std::fs::create_dir_all(from.join("Contents/MacOS")).unwrap();
    std::fs::write(from.join("Contents/Info.plist"), "plist").unwrap();
    std::fs::write(from.join("Contents/MacOS/KChess"), "program").unwrap();
    copy_tree(&from, &folder.join("copy.app")).unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("copy.app/Contents/MacOS/KChess")).unwrap(),
        "program"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("copy.app/Contents/Info.plist")).unwrap(),
        "plist"
    );
    assert!(copy_tree(&folder.join("gone.app"), &folder.join("none.app")).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

/// The downloads root is left as it is where it cannot be read, and a lock that is not a file
/// keeps its folder, though one with no lock at all goes; an installation's lock and an app's
/// folder need a root to be in.
#[test]
fn what_cannot_be_read_in_the_downloads_root_stays() {
    let folder = scratch("odd-root");
    super::super::clear_stopped(&folder.join("gone"));
    std::fs::create_dir_all(folder.join("app.lock")).unwrap();
    std::fs::create_dir_all(folder.join("app")).unwrap();
    std::fs::create_dir_all(folder.join("left")).unwrap();
    super::super::clear_stopped(&folder);
    assert!(folder.join("app").is_dir(), "its lock could not be opened");
    assert!(!folder.join("left").exists(), "no app holds it");
    super::super::prune_kept(&folder, |_| true);
    assert!(folder.join("app").is_dir(), "nothing is kept here to prune");
    assert!(super::super::Workspace::open(&folder.join("gone")).is_err());
    let taken = InstallLock::take(&folder.join("gone"), &folder.join("KChess.app"));
    assert!(
        taken
            .as_ref()
            .is_err_and(|cause| cause.starts_with("The update could not be installed (")),
        "{:?}",
        taken.map(|_| ())
    );
    // Tidying a Windows installation, or a .deb's without its root, touches nothing.
    let windows = Install {
        package: Package::WindowsInstaller,
        path: folder.join("app"),
    };
    tidy(Some(&windows), None);
    let deb = Install {
        package: Package::Deb,
        path: folder.join("app"),
    };
    tidy(Some(&deb), None);
    assert!(folder.join("app").is_dir());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A patch's .deb keeps the release's links as links, and its empty folders.
#[cfg(unix)]
#[test]
fn a_patched_deb_keeps_its_links() {
    use super::super::patch::{Patch, rebuild};
    let root = scratch("patch-links");
    let mut old = kchess_delta::Tree::new();
    old.insert("opt/KChess/kchess", super::file_node(b"program", true));
    let mut new = old.clone();
    new.insert(
        "usr/bin/kchess",
        kchess_delta::Node::Link("/opt/KChess/kchess".into()),
    );
    new.insert("var/lib/kchess", kchess_delta::Node::Dir);
    let installed = root.join("installed");
    std::fs::create_dir_all(installed.join("opt/KChess")).unwrap();
    std::fs::write(installed.join("opt/KChess/kchess"), "program").unwrap();
    let delta = root.join("update.delta");
    let extras = [("control.tar.gz".to_string(), b"control".to_vec())];
    std::fs::write(&delta, super::patch_between(&old, &new, &extras)).unwrap();
    let deb = rebuild(
        &Patch {
            delta: &delta,
            package: Package::Deb,
            install: &installed,
            root: &installed,
            current: "2026.11.0",
            version: "2026.11.1",
            deb: "KChess.deb",
        },
        &root.join("work"),
    )
    .unwrap();
    let bytes = std::fs::read(&deb).unwrap();
    let data_at = bytes.windows(8).position(|w| w == b"data.tar").unwrap() + 60;
    let entries = || {
        tar::Archive::new(&bytes[data_at..])
            .entries()
            .unwrap()
            .map(Result::unwrap)
            .map(|entry| {
                let path = entry.path().unwrap().to_string_lossy().into_owned();
                (path, entry.header().entry_type())
            })
            .collect::<Vec<_>>()
    };
    assert!(
        entries().contains(&("var/lib/kchess/".into(), tar::EntryType::Directory)),
        "an empty folder: {:?}",
        entries()
    );
    let mut archive = tar::Archive::new(&bytes[data_at..]);
    let link = archive
        .entries()
        .unwrap()
        .map(Result::unwrap)
        .find(|entry| entry.path().unwrap().ends_with("usr/bin/kchess"))
        .unwrap();
    assert_eq!(link.header().entry_type(), tar::EntryType::Symlink);
    assert_eq!(
        link.link_name().unwrap().unwrap().to_string_lossy(),
        "/opt/KChess/kchess"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A test build, a development one run from Cargo's `target`, never moves itself.
#[test]
fn a_test_build_stays_where_it_is() {
    assert!(!super::super::leave_bridge_folder());
}

/// A server that resumes a download says where its part starts and how long the whole is. A
/// part that ends short of that is a stopped download, resumed; an answer that does not start
/// where the resume asked replaces what was there (the checksum then judges it).
#[test]
fn a_resumed_part_is_held_to_the_length_the_server_gives() {
    use std::sync::atomic::Ordering::SeqCst;
    let folder = scratch("content-range");
    let fetch = |status: &'static str, body: &[u8], name: &str| {
        // `answers` writes the status line's text as given: the range goes in after it.
        let (server, asked) = super::answers(vec![(status, body.to_vec())]);
        let path = folder.join(name);
        std::fs::write(&path, b"the ").unwrap();
        let received = block_on(async move {
            let client = http()?;
            let mut part = super::super::Part::open(&path, 0).map_err(|cause| cause.to_string())?;
            let (progress, _heard) = futures::channel::mpsc::unbounded();
            receive_all(&client, &format!("{server}/pkg"), &mut part, &progress).await?;
            std::fs::read(&path).map_err(|cause| cause.to_string())
        });
        (received, asked.load(SeqCst))
    };
    assert_eq!(
        fetch(
            "206 Partial Content\r\nContent-Range: bytes 4-13/14",
            b"new KChess",
            "whole"
        ),
        (Ok(b"the new KChess".to_vec()), 1)
    );
    assert_eq!(
        fetch(
            "206 Partial Content\r\nContent-Range: bytes 4-13/40",
            b"new KChess",
            "short"
        ),
        (Ok(b"new KChess".to_vec()), 2)
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// A download needs a folder it can make to go in.
#[test]
fn a_download_needs_a_folder_to_go_in() {
    let folder = scratch("no-folder");
    std::fs::write(folder.join("file"), "").unwrap();
    let package = b"the new KChess".to_vec();
    let url = super::feed("2026.11.0", &package, |digest, name| {
        format!("{digest}  {name}\n")
    });
    let downloaded = block_on(super::check_and_download(url, folder.join("file/kept")));
    assert!(downloaded.is_err(), "{downloaded:?}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// Downloads go to this user's own cache folder, made private; none where it cannot be made, or
/// its owner cannot be told.
#[test]
fn downloads_go_to_a_private_folder_of_this_users_cache() {
    let cache = dirs::cache_dir().unwrap();
    assert_eq!(
        super::super::downloads_root(),
        downloads_in(&cache),
        "the same folder every start"
    );
    let folder = scratch("no-cache");
    std::fs::write(folder.join("file"), "").unwrap();
    assert!(downloads_in(&folder.join("file/cache")).is_err());
    // Whose a folder is, is asked of the folder it is made in (Unix).
    #[cfg(unix)]
    assert!(super::super::private_dir(&folder.join("updates"), &folder.join("gone")).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}
