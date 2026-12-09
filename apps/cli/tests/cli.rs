//! The command line as a person runs it: an embedded core over a scratch profile, a local game
//! played through stdin and saved to the library, and the errors of commands it cannot run.

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "a test waits for the programs it runs, on its own thread (allowed: some platforms run none)"
)]

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// The CLI under test, with no engine from the environment: CI sets `KCHESS_ENGINE_PATH` to a
/// real Stockfish, which a test's `--engine` would not replace.
fn kchess_cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kchess-cli"));
    command
        .env_remove("KCHESS_ENGINE_PATH")
        .env_remove("KCHESS_VARIANT_ENGINE_PATH");
    command
}

/// Runs `kchess-cli --embedded --no-credentials --data-dir <profile> <args>` with `input` on stdin.
fn cli(profile: &std::path::Path, args: &[&str], input: &str) -> Output {
    let mut child = kchess_cli()
        .args(["--embedded", "--no-credentials", "--data-dir"])
        .arg(profile)
        .args(args)
        // Never the person's own profile or the shared service.
        .env("KCHESS_USER_DATA_DIR", profile)
        .env_remove("KCHESS_SERVICE_BINARY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("kchess-cli starts");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("input");
    child.wait_with_output().expect("kchess-cli finishes")
}

fn lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

#[test]
fn a_local_game_is_played_through_stdin_and_kept_in_the_library() {
    let profile = tempfile::tempdir().expect("profile");
    let played = cli(
        profile.path(),
        &["local"],
        "e2e4\nzzzz\ne7e5\n\nstatus\nundo\ndraw\nnew\nf2f4\nresign\nquit\n",
    );
    assert!(played.status.success(), "{played:?}");
    let states = lines(&played);
    let moves: Vec<Value> = states.iter().map(|state| state["moves"].clone()).collect();
    assert_eq!(
        moves,
        [
            json!([]),
            json!(["e2e4"]),
            // The illegal move changes nothing.
            json!(["e2e4"]),
            json!(["e2e4", "e7e5"]),
            json!(["e2e4", "e7e5"]),
            json!(["e2e4"]),
            json!(["e2e4"]),
            json!([]),
            json!(["f2f4"]),
            json!(["f2f4"]),
        ]
    );
    assert_eq!(states[6]["result"]["reason"], json!("Draw agreed"));
    assert_eq!(
        states[9]["result"],
        json!({ "winner": "white", "reason": "Black resigned" })
    );
    assert!(String::from_utf8_lossy(&played.stderr).contains("Illegal move or game unavailable."));

    // Both finished games are in the history, newest first.
    let library = cli(profile.path(), &["library"], "");
    assert!(library.status.success(), "{library:?}");
    let library = &lines(&library)[0];
    let games = library["games"].as_array().expect("games");
    assert_eq!(games.len(), 2);
    assert_eq!(
        (games[0]["result"].clone(), games[0]["moves"].clone()),
        (json!("1-0"), json!(["f2f4"]))
    );
    assert_eq!(games[1]["result"], json!("1/2-1/2"));
    assert!(games.iter().all(|game| game["source"] == json!("board")));

    // Any core method by name, with JSON arguments inline or from a file.
    let called = cli(profile.path(), &["call", "loadData"], "");
    assert!(called.status.success(), "{called:?}");
    assert!(lines(&called)[0].is_object());
    let arguments = profile.path().join("arguments.json");
    std::fs::write(&arguments, "[]").expect("arguments");
    let from_file = cli(
        profile.path(),
        &[
            "call",
            "library",
            "--args-file",
            &arguments.to_string_lossy(),
        ],
        "",
    );
    assert_eq!(
        lines(&from_file)[0]["games"].as_array().map(Vec::len),
        Some(2)
    );
    let status = cli(profile.path(), &["status"], "");
    assert!(status.status.success(), "{status:?}");
    assert!(lines(&status)[0].get("engine").is_some());
}

/// What `child` printed once it finished, which it must within `limit`: a command that never
/// ends is stopped and fails its test there, rather than hang it.
#[cfg(unix)]
fn finished_within(child: std::process::Child, limit: std::time::Duration) -> Output {
    let pid = child.id().to_string();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(child.wait_with_output());
    });
    match finished.recv_timeout(limit) {
        Ok(output) => output.expect("kchess-cli finishes"),
        Err(_) => {
            let _ = Command::new("kill").args(["-KILL", &pid]).status();
            panic!("kchess-cli did not finish within {limit:?}");
        }
    }
}

/// The scripted engine (`kchess-fake-uci`, built first) as the copy `engine-quick`: its
/// streaming `search` mode, with every timed search cut to a few milliseconds.
#[cfg(unix)]
fn scripted_engine() -> std::path::PathBuf {
    scripted_engine_in("quick")
}

/// The scripted engine in `mode` (`search`, `quick`, `review`), chosen by its copy's name.
#[cfg(unix)]
fn scripted_engine_in(mode: &str) -> std::path::PathBuf {
    let fake = kchess_testkit::build::workspace_binary("kchess-core", "kchess-fake-uci")
        .expect("the scripted engine builds");
    let target = fake.path().parent().expect("target folder").to_path_buf();
    // A copy of this call's own, so tests running at once never share a half-written file.
    // One folder per call: the tests of this binary run at once, in one process.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let folder = target.join(format!("cli-engine-{mode}-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("engine folder");
    let copy = folder.join(format!("engine-{mode}"));
    fake.copy_to(&copy).expect("copy the scripted engine");
    copy
}

/// A local stand-in for lichess.org: answers every request with what `reply` gives for its path
/// (a content type and a body), and records the paths asked for.
struct Lichess {
    base: String,
    paths: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

/// Appended to a reply's content type: its body is sent and the stream stays open, as a live
/// game's does.
const KEPT_OPEN: &str = "; kept-open";

impl Lichess {
    fn serve(reply: impl Fn(&str) -> (&'static str, String) + Send + 'static) -> Lichess {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let paths = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = std::sync::Arc::clone(&paths);
        std::thread::spawn(move || {
            // The streams answered `KEPT_OPEN`, held so they never end.
            let mut kept = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().expect("stream"));
                let mut request = String::new();
                if reader.read_line(&mut request).is_err() {
                    continue;
                }
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut header = String::new();
                while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
                    header.clear();
                }
                seen.lock().expect("paths").push(path.clone());
                let (kind, body) = reply(&path);
                if let Some(kind) = kind.strip_suffix(KEPT_OPEN) {
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\n\
                         transfer-encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n",
                        body.len()
                    );
                    kept.push(stream);
                    continue;
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\
                     connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Lichess { base, paths }
    }

    /// `kchess-cli <args>` over a scratch profile, reaching this stand-in for Lichess.
    fn cli(&self, profile: &std::path::Path, args: &[&str], input: &str) -> Output {
        let mut child = kchess_cli()
            .args(["--embedded", "--no-credentials", "--data-dir"])
            .arg(profile)
            .args(args)
            .env("KCHESS_USER_DATA_DIR", profile)
            .env("KCHESS_STORE_DEBUG", "1")
            .env("KCHESS_TEST_LICHESS_BASE", &self.base)
            .env_remove("KCHESS_SERVICE_BINARY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("kchess-cli starts");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("input");
        child.wait_with_output().expect("kchess-cli finishes")
    }

    fn paths(&self) -> Vec<String> {
        self.paths.lock().expect("paths").clone()
    }
}

