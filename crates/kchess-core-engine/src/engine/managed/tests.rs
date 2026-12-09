//! The managed engine's install and its security cases: digest,
//! archive traversal and links, failed handoff, failed probe, cancellation. A local HTTP server
//! stands in for GitHub; archives are generated in the test.

use crate::test_host::TestHost;
use std::collections::HashMap;
use std::future::Future;
use std::io::{Cursor, Write};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

const EXE: &str = "stockfish";
const LINUX_ASSET: &str = "stockfish-linux-x86-64-universal.tar.gz";

type Hits = Arc<Mutex<Vec<String>>>;

/// A route: path, status and body.
struct Route(&'static str, u16, Vec<u8>);

/// Serve `routes` (built with the server's base URL) on 127.0.0.1 until the test ends.
async fn serve(build: impl FnOnce(&str) -> Vec<Route>) -> (String, Hits) {
    serve_failing(Vec::new(), build).await
}

/// As `serve`, but each `(path, statuses)` first answers those statuses, one request each.
async fn serve_failing(
    failing: Vec<(&'static str, Vec<u16>)>,
    build: impl FnOnce(&str) -> Vec<Route>,
) -> (String, Hits) {
    let failing: Arc<Mutex<HashMap<String, std::collections::VecDeque<u16>>>> =
        Arc::new(Mutex::new(
            failing
                .into_iter()
                .map(|(path, statuses)| (path.to_string(), statuses.into()))
                .collect(),
        ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes: Arc<HashMap<String, (u16, Vec<u8>)>> = Arc::new(
        build(&base)
            .into_iter()
            .map(|Route(path, status, body)| (path.to_string(), (status, body)))
            .collect(),
    );
    let hits: Hits = Arc::new(Mutex::new(Vec::new()));
    let served = Arc::clone(&hits);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let routes = Arc::clone(&routes);
            let hits = Arc::clone(&served);
            let failing = Arc::clone(&failing);
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while head.len() < 16_384 {
                    match socket.read(&mut byte).await {
                        Ok(1) => head.push(byte[0]),
                        _ => break,
                    }
                    if head.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                let path = text.split_whitespace().nth(1).unwrap_or("/").to_string();
                // A request with a token is recorded with it.
                let authorization = text.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("authorization")
                        .then(|| value.trim().to_string())
                });
                hits.lock().unwrap().push(match authorization {
                    Some(value) => format!("{path} ({value})"),
                    None => path.clone(),
                });
                let failure = failing
                    .lock()
                    .unwrap()
                    .get_mut(&path)
                    .and_then(|statuses| statuses.pop_front());
                let (status, body) = match failure {
                    Some(status) => (status, b"unavailable".to_vec()),
                    None => routes
                        .get(&path)
                        .cloned()
                        .unwrap_or((404, b"missing".to_vec())),
                };
                let response = format!(
                    "HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                kchess_core_base::loopback::close_after_client(&mut socket).await;
            });
        }
    });
    (base, hits)
}

fn release(tag: &str, assets: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({ "tag_name": tag, "assets": assets })).unwrap()
}

fn asset(name: &str, url: &str, size: usize, digest: Option<String>) -> Value {
    json!({ "name": name, "browser_download_url": url, "size": size, "digest": digest })
}

fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&Sha256::digest(bytes)))
}

/// A fake UCI engine: answers `uci` with `uciok` and `isready` with `readyok`, then exits at end
/// of input.
const FAKE_ENGINE: &str = "#!/bin/sh\nwhile read line; do\n  if [ \"$line\" = uci ]; then echo id name Fake; echo uciok; fi\n  if [ \"$line\" = isready ]; then echo readyok; fi\ndone\n";

/// One archive member.
enum Member<'a> {
    File(&'a str, &'a [u8]),
    #[cfg(unix)]
    Dir(&'a str),
    Link(&'a str, &'a str),
}

fn set_raw_name(header: &mut tar::Header, name: &str) {
    // Bypasses `Header::set_path`, so hostile names (`../x`, absolute) reach the extractor.
    let bytes = name.as_bytes();
    header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
}

fn tar_gz(members: &[Member]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for member in members {
        let mut header = tar::Header::new_old();
        match member {
            Member::File(name, data) => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(data.len() as u64);
                header.set_mode(0o755);
                set_raw_name(&mut header, name);
                header.set_cksum();
                builder.append(&header, *data).unwrap();
            }
            #[cfg(unix)]
            Member::Dir(name) => {
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_mode(0o755);
                set_raw_name(&mut header, name);
                header.set_cksum();
                builder.append(&header, std::io::empty()).unwrap();
            }
            Member::Link(name, target) => {
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header.set_mode(0o777);
                set_raw_name(&mut header, name);
                header.set_link_name(target).unwrap();
                header.set_cksum();
                builder.append(&header, std::io::empty()).unwrap();
            }
        }
    }
    let tar_bytes = builder.into_inner().unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn zip_bytes(files: &[(&str, &[u8])], symlink: Option<(&str, &str)>) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    if let Some((name, target)) = symlink {
        writer.add_symlink(name, target, options).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn location(dir: &Path, base: &str) -> ManagedLocation {
    let mut location = ManagedLocation::new(dir.to_path_buf());
    location.release_url = format!("{base}/release");
    location.target = Target {
        platform: "linux",
        arch: "x64",
    };
    location
}

/// Install a version that is already on disk, to be replaced by an install.
fn seed_installed(dir: &Path, version: &str, binary: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(EXE), binary).unwrap();
    std::fs::write(dir.join(VERSION_FILE), format!("{version}\n")).unwrap();
}

fn assert_kept_old_version(dir: &Path) {
    assert_eq!(
        std::fs::read_to_string(dir.join(EXE)).unwrap(),
        "old engine"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(VERSION_FILE))
            .unwrap()
            .trim(),
        "sf_16"
    );
    assert!(!dir.join(format!("{EXE}.pending")).exists());
    assert!(!dir.join(format!("{VERSION_FILE}.pending")).exists());
}

struct Resume(Arc<AtomicUsize>);

impl Drop for Resume {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy)]
enum HandoffMode {
    Allow,
    Refuse,
    #[cfg(unix)]
    Hang,
}

struct TestHandoff {
    mode: HandoffMode,
    suspended: Arc<AtomicUsize>,
    resumed: Arc<AtomicUsize>,
}

impl TestHandoff {
    fn new(mode: HandoffMode) -> Arc<TestHandoff> {
        Arc::new(TestHandoff {
            mode,
            suspended: Arc::new(AtomicUsize::new(0)),
            resumed: Arc::new(AtomicUsize::new(0)),
        })
    }
}

impl EngineHandoff for TestHandoff {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>> {
        Box::pin(async move {
            match self.mode {
                HandoffMode::Allow => {
                    self.suspended.fetch_add(1, Ordering::SeqCst);
                    Ok(Box::new(Resume(Arc::clone(&self.resumed))) as EngineGuard)
                }
                HandoffMode::Refuse => Err(CoreError::new("owners refused")),
                #[cfg(unix)]
                HandoffMode::Hang => std::future::pending().await,
            }
        })
    }
}

// --- Install and update ---

#[tokio::test]
async fn deletes_only_its_own_directory_under_engine_maintenance() {
    let host = TestHost::default();
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(engine.join(executable_name()), "binary").unwrap();
    let handoff = TestHandoff::new(HandoffMode::Allow);
    let mut location = ManagedLocation::new(engine.clone());
    location.handoff = Some(handoff.clone());
    delete_managed_engine(&host, &location).await.unwrap();
    assert_eq!(handoff.suspended.load(Ordering::SeqCst), 1);
    assert_eq!(handoff.resumed.load(Ordering::SeqCst), 1);
    assert!(!engine.exists());
}

// --- Install: verified replacement ---

#[cfg(unix)]
#[tokio::test]
async fn installs_the_verified_release_and_records_its_version() {
    let archive = tar_gz(&[
        Member::Dir("stockfish/"),
        Member::File("stockfish/README.md", b"docs"),
        Member::File("stockfish/stockfish-ubuntu", FAKE_ENGINE.as_bytes()),
    ]);
    let digest = sha256(&archive);
    let size = archive.len();
    let (base, hits) = serve(|base| {
        vec![
            Route(
                "/release",
                200,
                release(
                    "sf_18",
                    vec![asset(
                        LINUX_ASSET,
                        &format!("{base}/asset"),
                        size,
                        Some(digest),
                    )],
                ),
            ),
            Route("/asset", 200, archive),
        ]
    })
    .await;
    let host = TestHost::default();
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    let meter = Arc::new(crate::usage::UsageLog::default());
    let mut at = location(&engine, &base);
    at.meter = meter.clone();
    let result = install_managed_engine(&host, &at).await.unwrap();
    assert_eq!(result.version, "sf_18");
    assert!(result.updated && result.installed);
    assert_eq!(
        std::fs::read_to_string(engine.join(VERSION_FILE)).unwrap(),
        "sf_18\n"
    );
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(engine.join(EXE)).unwrap().permissions(),
    );
    assert_eq!(mode & 0o777, 0o755);
    assert!(!engine.join(format!("{EXE}.pending")).exists());
    assert_eq!(*hits.lock().unwrap(), ["/release", "/asset"]);
    // The release check, then the download: one request and its bytes each.
    let usage = meter.counted();
    assert_eq!(usage.len(), 2);
    assert!(usage.iter().all(|u| u["requests"] == 1));
    assert!(usage[0]["bytes"].as_u64().unwrap() > 0);
    assert_eq!(usage[1]["bytes"], size as u64);
}

// --- Archive safety ---

#[test]
fn zip_archives_extract_named_files_and_directories() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("engine.zip");
    std::fs::write(
        &archive,
        zip_bytes(&[("stockfish/bin/stockfish.exe", b"engine")], None),
    )
    .unwrap();
    let out = root.path().join("out");
    extract(ArchiveKind::Zip, &archive, &out, None).unwrap();
    assert_eq!(
        std::fs::read(out.join("stockfish/bin/stockfish.exe")).unwrap(),
        b"engine"
    );
}

#[test]
fn zip_archives_refuse_traversal_absolute_paths_and_links() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("a.zip");
    let cases: [(Vec<u8>, &str); 3] = [
        (
            zip_bytes(&[("../escape", b"x")], None),
            "Stockfish archive has an unsafe path.",
        ),
        (
            zip_bytes(&[("/abs/escape", b"x")], None),
            "Stockfish archive has an unsafe path.",
        ),
        (
            zip_bytes(&[], Some(("stockfish", "/bin/sh"))),
            "Stockfish archive contains a link.",
        ),
    ];
    for (index, (bytes, expected)) in cases.iter().enumerate() {
        std::fs::write(&archive, bytes).unwrap();
        let out = root.path().join(format!("out{index}"));
        let error = extract(ArchiveKind::Zip, &archive, &out, None).unwrap_err();
        assert_eq!(error.message, *expected);
    }
    assert!(!root.path().join("escape").exists());
}

// --- Handoff, cancellation and deadlines ---

// --- Asset choice ---

fn names(names: &[&str]) -> Vec<ReleaseAsset> {
    names
        .iter()
        .map(|name| ReleaseAsset {
            name: name.to_string(),
            browser_download_url: None,
            size: None,
            digest: None,
        })
        .collect()
}

#[test]
fn expected_digest_requires_a_sha256_hex_digest() {
    let hex64 = "ab".repeat(32);
    assert_eq!(
        expected_digest(Some(&format!("sha256:{}", hex64.to_uppercase()))),
        Some(hex64)
    );
    assert_eq!(expected_digest(Some("md5:abc")), None);
    assert_eq!(expected_digest(Some("sha256:short")), None);
    assert_eq!(expected_digest(None), None);
}

#[test]
fn an_official_release_downloads_from_the_official_repository_only() {
    let asset = "stockfish-linux-x86-64-universal.tar.gz";
    let official = format!("{DOWNLOAD_BASE}sf_19/{asset}");
    for release in [RELEASE_URL.to_string(), tag_url("sf_19")] {
        assert!(download_allowed(&release, "sf_19", asset, &official));
        for elsewhere in [
            format!("https://evil.example/{asset}"),
            format!("{DOWNLOAD_BASE}sf_18/{asset}"),
            format!(
                "http://github.com/official-stockfish/Stockfish/releases/download/sf_19/{asset}"
            ),
        ] {
            assert!(
                !download_allowed(&release, "sf_19", asset, &elsewhere),
                "{elsewhere}"
            );
        }
    }
    // A local test endpoint serves its own assets.
    assert!(download_allowed(
        "http://127.0.0.1:9/release",
        "sf_19",
        asset,
        "http://127.0.0.1:9/a"
    ));
}

static WRONG_PIN: PinnedRelease = PinnedRelease {
    tag: "sf_17",
    assets: &[(
        "linux",
        "x64",
        LINUX_ASSET,
        "0000000000000000000000000000000000000000000000000000000000000000",
    )],
};

static OTHER_TAG: PinnedRelease = PinnedRelease {
    tag: "sf_19",
    assets: &[(
        "linux",
        "x64",
        LINUX_ASSET,
        "0000000000000000000000000000000000000000000000000000000000000000",
    )],
};

