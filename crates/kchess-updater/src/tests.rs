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
/// test forks meanwhile (one that does not hold `PROCESSES`) holds a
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
                // (`kchess_testkit::HANG_UP_WAIT`).
                let _ = stream.set_read_timeout(Some(kchess_testkit::HANG_UP_WAIT));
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
            let _ = stream.set_read_timeout(Some(kchess_testkit::HANG_UP_WAIT));
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    (base, asked)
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
fn a_developer_id_update_must_be_signed_through_apple() {
    assert_eq!(
        super::developer_requirement("com.kchess.app", "TEAM123"),
        "=anchor apple generic and identifier \"com.kchess.app\" \
         and certificate leaf[subject.OU] = \"TEAM123\""
    );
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
            let _ = stream.set_read_timeout(Some(kchess_testkit::HANG_UP_WAIT));
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    (base, asked)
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

/// A release offering `version` for this platform's package, as the feed answers it.
fn release_json(version: &str) -> serde_json::Value {
    let package = Package::for_platform().unwrap();
    let name = asset_name(version, package).unwrap();
    serde_json::json!({
        "tag_name": format!("v{version}"),
        "assets": [{ "name": name, "browser_download_url": "http://127.0.0.1:9/pkg", "size": 1 }],
    })
}

mod tools;
