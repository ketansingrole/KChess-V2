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

/// 2026-11-11: `--data-dir` alone (no `KCHESS_USER_DATA_DIR`) gave the scratch profile the
/// person's own downloaded engine in `~/.kchess/engines`, which installing or deleting it there
/// then replaced. A scratch profile keeps its own, as the app's do.
#[test]
fn a_scratch_profile_keeps_its_own_engine() {
    let home = tempfile::tempdir().expect("home");
    let profile = tempfile::tempdir().expect("profile");
    let output = kchess_cli()
        .args(["--embedded", "--no-credentials", "--data-dir"])
        .arg(profile.path())
        .arg("status")
        .env_remove("KCHESS_USER_DATA_DIR")
        .env_remove("KCHESS_SERVICE_BINARY")
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .expect("kchess-cli finishes");
    assert!(output.status.success(), "{output:?}");
    let status = &lines(&output)[0];
    let managed = std::path::PathBuf::from(
        status["engine"]["managed"]["path"]
            .as_str()
            .expect("the managed engine's path"),
    );
    assert!(
        managed.starts_with(profile.path()),
        "{} is outside {}",
        managed.display(),
        profile.path().display()
    );
    assert!(
        !home.path().join(".kchess").exists(),
        "the person's engines were touched"
    );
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

/// `analyze` streams the engine's lines and ends with the search: it once kept waiting for
/// Ctrl-C after the last update.
#[cfg(unix)]
#[test]
fn analyze_streams_until_its_search_ends() {
    let profile = tempfile::tempdir().expect("profile");
    let engine = scripted_engine();
    let output = kchess_cli()
        .args(["--embedded", "--no-credentials", "--data-dir"])
        .arg(profile.path())
        .arg("--engine")
        .arg(&engine)
        .args(["analyze", "startpos"])
        .env("KCHESS_USER_DATA_DIR", profile.path())
        .env_remove("KCHESS_SERVICE_BINARY")
        .stdin(Stdio::null())
        .output()
        .expect("kchess-cli finishes");
    assert!(output.status.success(), "{output:?}");
    let updates: Vec<Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("an analysis update"))
        .collect();
    assert_eq!(updates[0]["lines"][0]["pv"][0], "e2e4", "{updates:?}");
    let last = updates.last().expect("an update");
    assert_eq!(last["done"], true, "{last}");
    let _ = std::fs::remove_dir_all(engine.parent().expect("engine folder"));
}
