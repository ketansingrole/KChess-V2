//! The voice model cache: its install check, shared preparation,
//! offline reuse, checksum and corruption handling, failed and interrupted downloads, unsafe
//! archives, and responsiveness while a large model is prepared. A local HTTP server stands in
//! for the model's host, and archives are generated in the test.

use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_core_base::loopback::close_after_client;
use kchess_core_base::test_host::TestHost;
use kchess_core_voice::voice::{
    Archive, Listener, MAX_DOWNLOAD_BYTES, Phase, Progress, Status, VoiceModel, VoiceModelCache,
};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

const NAME: &str = "test-model";

/// One scripted answer to a request.
#[derive(Clone)]
enum Reply {
    /// A complete response with this status and body.
    Body(u16, Vec<u8>),
    /// A 200 whose declared length is longer than the body that follows; the connection closes.
    Interrupted(Vec<u8>),
    /// A 200 that declares this many bytes and sends none.
    Declared(u64),
    /// Waits for the gate, then answers with the body.
    Gate(Arc<Notify>, Vec<u8>),
}

struct Server {
    base: String,
    requests: Arc<AtomicUsize>,
}

impl Server {
    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

/// Serve `handler(n)` as the reply to the n-th request (counting from zero).
async fn serve(handler: impl Fn(usize) -> Reply + Send + Sync + 'static) -> Server {
    serve_shared(Arc::new(handler)).await
}

/// `serve`, not generic: its tasks are compiled once, not once per test's handler.
async fn serve_shared(handler: Arc<dyn Fn(usize) -> Reply + Send + Sync>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fixture");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&requests);
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let index = counter.fetch_add(1, Ordering::SeqCst);
            let reply = handler(index);
            tokio::spawn(async move {
                let _ = answer(&mut socket, reply).await;
            });
        }
    });
    Server { base, requests }
}

async fn answer(socket: &mut TcpStream, reply: Reply) -> std::io::Result<()> {
    read_head(socket).await?;
    match reply {
        Reply::Body(status, body) => {
            socket
                .write_all(head(status, body.len() as u64).as_bytes())
                .await?;
            socket.write_all(&body).await?;
        }
        Reply::Interrupted(body) => {
            socket
                .write_all(head(200, body.len() as u64 + 1_000).as_bytes())
                .await?;
            socket.write_all(&body).await?;
            return socket.shutdown().await;
        }
        Reply::Declared(length) => {
            // The client refuses on the declared length alone and hangs up.
            socket.write_all(head(200, length).as_bytes()).await?;
        }
        Reply::Gate(gate, body) => {
            gate.notified().await;
            socket
                .write_all(head(200, body.len() as u64).as_bytes())
                .await?;
            socket.write_all(&body).await?;
        }
    }
    // A complete response: the client hangs up first.
    close_after_client(socket).await;
    Ok(())
}

fn head(status: u16, length: u64) -> String {
    let reason = match status {
        200 => "OK",
        503 => "Service Unavailable",
        _ => "Status",
    };
    format!("HTTP/1.1 {status} {reason}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")
}

async fn read_head(socket: &mut TcpStream) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let read = socket.read(&mut chunk).await?;
        if read == 0 || buffer.len() > 64 * 1024 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            return Ok(());
        }
    }
}

/// A zip with the given members, deflated unless `stored` (large fixtures are stored, so the
/// test measures the preparation rather than the compression).
fn zip_of(entries: &[(&str, &[u8])], stored: bool) -> Vec<u8> {
    use zip::write::SimpleFileOptions;
    let method = if stored {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    };
    let options = SimpleFileOptions::default().compression_method(method);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .add_directory(format!("{NAME}/"), options)
        .expect("directory");
    for (name, data) in entries {
        writer.start_file(*name, options).expect("start");
        writer.write_all(data).expect("write");
    }
    writer.finish().expect("finish").into_inner()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn model_for(base: &str, zip: &[u8]) -> VoiceModel {
    VoiceModel {
        name: NAME.into(),
        url: format!("{base}/model.zip"),
        sha256: sha256(zip),
    }
}

fn cache_in(directory: &Path, base: &str, zip: &[u8]) -> (VoiceModelCache, Arc<TestHost>) {
    let logs = TestHost::new();
    let cache = VoiceModelCache::new(
        logs.clone(),
        Arc::new(kchess_core_store::usage::Unmetered),
        directory.to_path_buf(),
        Archive::Url(format!("{base}/model.zip")),
        model_for(base, zip),
    );
    (cache, logs)
}

fn listener_of(phases: &Arc<Mutex<Vec<Phase>>>) -> Listener {
    let phases = Arc::clone(phases);
    Arc::new(move |progress: &Progress| {
        phases.lock().expect("phase lock").push(progress.phase);
    })
}

fn entries(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("read directory")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

const MODEL_FILE: &[u8] = b"test model";

fn model_zip() -> Vec<u8> {
    zip_of(
        &[
            ("test-model/am/final.mdl", MODEL_FILE),
            ("test-model/conf/model.conf", b"--sample-frequency=16000"),
        ],
        false,
    )
}

/// The size of everything `model_zip` unpacks.
fn model_bytes() -> u64 {
    (MODEL_FILE.len() + b"--sample-frequency=16000".len()) as u64
}

fn idle(installed: bool, bytes: u64) -> Status {
    Status {
        installed,
        bytes,
        busy: false,
        progress: None,
    }
}

#[tokio::test]
async fn checks_installation_without_downloading_and_rejects_a_damaged_cache() {
    let zip = model_zip();
    let body = zip.clone();
    let server = serve(move |_| Reply::Body(200, body.clone())).await;
    let directory = tempfile::tempdir().expect("directory");
    let (cache, _) = cache_in(directory.path(), &server.base, &zip);

    assert_eq!(cache.status().await, idle(false, 0));
    assert_eq!(server.requests(), 0);
    cache.ensure(None).await.expect("ensure");
    assert_eq!(cache.status().await, idle(true, model_bytes()));
    assert_eq!(server.requests(), 1);

    let file = cache.path().join("am/final.mdl");
    let mut damaged = fs::read(&file).expect("model file");
    *damaged.last_mut().expect("byte") ^= 1;
    fs::write(&file, &damaged).expect("damage");
    assert_eq!(cache.status().await, idle(false, 0));
    assert_eq!(server.requests(), 1);
}

/// An earlier release's cache: the model repacked as `model.tar.gz` (folder `NAME/`) with the
/// marker naming the zip it came from and the archive's own size and SHA-256.
fn write_legacy(directory: &Path, zip: &[u8], members: &[(&str, &[u8])]) {
    let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    for (name, data) in members {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, name, *data)
            .expect("member");
    }
    let archive = builder.into_inner().expect("tar").finish().expect("gzip");
    fs::write(directory.join("model.tar.gz"), &archive).expect("legacy");
    let marker = serde_json::json!({
        "source": sha256(zip),
        "sha256": sha256(&archive),
        "size": archive.len(),
    });
    fs::write(directory.join("model.tar.gz.json"), marker.to_string()).expect("legacy marker");
}

fn cache_at_unreachable(directory: &Path, zip: &[u8]) -> (VoiceModelCache, Arc<TestHost>) {
    cache_in(directory, "http://127.0.0.1:9", zip)
}

