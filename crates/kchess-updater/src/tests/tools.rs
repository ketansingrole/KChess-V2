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
