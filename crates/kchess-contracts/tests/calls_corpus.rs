//! Every core method's arguments and answer read back from their JSON as they were written.
//!
//! A frontend and the core meet only through the JSON of a call: its arguments as the checks read
//! them (`check_arguments`) and its answer as the frontend reads it (`reread_answer`, the method's
//! answer type). A type whose JSON reads back as something else (a field written under one name
//! and read under another, one left out when empty that the reader requires, a number written
//! whole and read as text) breaks that method for every frontend, though each side's own tests
//! pass. This checks each method on a sample of a call the test suites made:
//!
//! - its arguments pass their checks, and what the checks keep passes them again unchanged, also
//!   after crossing as text;
//! - its answer reads as its type and is written again exactly as the core wrote it, also after
//!   crossing as text.
//!
//! `calls_corpus.json` holds one sample per method. `cargo xtask calls-corpus` records the
//! suites' calls (`kchess_core::record`) and writes it again: a sample that still reads back
//! stays, and a method with none, or one that no longer reads back, takes the smallest call the
//! suites made. Run it when a method is added or its arguments or answer change shape.

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kchess_contracts::core_api::{METHODS, check_arguments, reread_answer};
use serde_json::{Value, json};

/// The methods with no sample yet, as no test suite calls them through the core. Each one added
/// to a suite (or to the corpus by hand) comes off this list; the test refuses a stale entry.
/// `installEngine`'s sample is written by hand: through the core it downloads only the official
/// Stockfish release (`engine::managed::download_allowed`), which no test reaches.
const UNSAMPLED: &[&str] = &[];

fn corpus_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/calls_corpus.json")
}

/// One call: its method, its arguments and its answer, as JSON carried them.
fn sample(case: &Value) -> (&str, Vec<Value>, Value) {
    let method = case["method"].as_str().expect("a method");
    let args = case["args"].as_array().expect("arguments").clone();
    (method, args, case["answer"].clone())
}

/// `value` written as text and read again, as it crosses a pipe or a socket.
fn through_text(value: &Value) -> Value {
    serde_json::from_str(&value.to_string()).expect("JSON reads back")
}

/// What is wrong with a sample, or `None`.
fn fault(method: &str, args: Vec<Value>, answer: Value) -> Option<String> {
    let checked = match check_arguments(method, args) {
        None => return Some("not a core method".into()),
        Some(Err(refused)) => return Some(format!("its arguments are refused: {refused}")),
        Some(Ok(checked)) => checked,
    };
    for again in [
        checked.clone(),
        through_text(&json!(checked)).as_array()?.clone(),
    ] {
        match check_arguments(method, again) {
            Some(Ok(kept)) if kept == checked => {}
            other => return Some(format!("its checked arguments read back as {other:?}")),
        }
    }
    let read = match reread_answer(method, answer.clone()) {
        Some(Ok(read)) => read,
        other => return Some(format!("its answer does not read: {other:?}")),
    };
    if read != answer {
        return Some(format!("its answer {answer} reads back as {read}"));
    }
    match reread_answer(method, through_text(&answer)) {
        Some(Ok(read)) if read == answer => None,
        other => Some(format!("its answer read from text is {other:?}")),
    }
}

/// Where a recorded path's folder was. The corpus keeps the file's name under it, and the test
/// puts this computer's temporary folder in its place, so a check that wants an absolute path
/// reads one on every system and the corpus names no one's folders.
const PROFILE: &str = "{profile}";

/// `value` with each string that is a path of this machine written as `{profile}/<its file>`.
fn scrubbed(value: Value) -> Value {
    match value {
        Value::String(text) if Path::new(&text).is_absolute() && names_a_path(&text) => {
            let name = Path::new(&text)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            Value::String(format!("{PROFILE}/{name}"))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(scrubbed).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, scrubbed(value)))
                .collect(),
        ),
        other => other,
    }
}

/// `value` with `{profile}` as this computer's temporary folder.
fn placed(value: Value) -> Value {
    match value {
        Value::String(text) if text.starts_with(PROFILE) => {
            let folder = std::env::temp_dir();
            Value::String(text.replacen(PROFILE, &folder.display().to_string(), 1))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(placed).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, placed(value)))
                .collect(),
        ),
        other => other,
    }
}

/// Whether `text` names a folder of this machine (a profile's, a temporary file's): what
/// `scrubbed` leaves of one, inside a longer text, keeps the sample out of the corpus.
fn names_a_path(text: &str) -> bool {
    [
        "/Users/",
        "/home/",
        "/private/",
        "/var/",
        "/tmp/",
        ":\\\\",
        "\\\\Users\\\\",
    ]
    .iter()
    .any(|path| text.contains(path))
}

/// The smallest sample of each method among the calls recorded in `folder`
/// (`KCHESS_RECORD_CALLS`), leaving out those naming a path. One that reads back is kept over
/// one that does not; a method none of whose calls reads back keeps its smallest, so the test
/// names it rather than the method going unsampled.
fn chosen(folder: &Path) -> BTreeMap<String, Value> {
    // By method: whether it is at fault, its size and its text, the least kept.
    let mut chosen: BTreeMap<String, (bool, usize, String)> = BTreeMap::new();
    for entry in std::fs::read_dir(folder).expect("the recorded calls") {
        let text = std::fs::read_to_string(entry.expect("a file").path()).expect("calls");
        for line in text.lines() {
            let Ok(case) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let case = scrubbed(case);
            let line = case.to_string();
            if names_a_path(&line) {
                continue;
            }
            let here = placed(case);
            let (method, args, answer) = sample(&here);
            // A host's reply crosses as a call too, but is no method of the core.
            if !METHODS.iter().any(|known| known.name == method) {
                continue;
            }
            let key = (
                fault(method, args, answer).is_some(),
                line.len(),
                line.clone(),
            );
            if chosen.get(method).is_none_or(|kept| key < *kept) {
                chosen.insert(method.to_string(), key);
            }
        }
    }
    chosen
        .into_iter()
        .map(|(method, (_, _, line))| (method, serde_json::from_str(&line).expect("a call")))
        .collect()
}

/// The corpus's samples of methods that still exist and that still read back.
fn still_good() -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(corpus_path()) else {
        return Vec::new();
    };
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    cases
        .into_iter()
        .filter(|case| {
            let here = placed(case.clone());
            let (method, args, answer) = sample(&here);
            METHODS.iter().any(|known| known.name == method)
                && fault(method, args, answer).is_none()
        })
        .collect()
}

#[test]
fn every_method_reads_back_from_its_json() {
    if let Some(folder) = kchess_host::env::var("KCHESS_RECORD_CALLS")
        && kchess_host::env::var("KCHESS_WRITE_CORPUS").as_deref() == Some("1")
    {
        let mut chosen = chosen(Path::new(&folder));
        // A sample that still reads back stays as it was: a new recording differs in its ids and
        // times alone, and rewriting every sample with them hid the samples that changed.
        for case in still_good() {
            let method = case["method"].as_str().expect("a method").to_string();
            chosen.insert(method, case);
        }
        let cases: Vec<Value> = chosen.into_values().collect();
        let text = serde_json::to_string_pretty(&cases).expect("the corpus");
        std::fs::write(corpus_path(), format!("{text}\n")).expect("written");
        let sampled: Vec<&str> = cases.iter().filter_map(|c| c["method"].as_str()).collect();
        let missing: Vec<&str> = METHODS
            .iter()
            .map(|method| method.name)
            .filter(|name| !sampled.contains(name))
            .collect();
        println!("no sample of {} methods: {missing:#?}", missing.len());
        return;
    }
    let text = std::fs::read_to_string(corpus_path()).expect("the corpus");
    let cases: Vec<Value> = serde_json::from_str(&text).expect("the corpus reads");
    let mut faults = Vec::new();
    let mut sampled = Vec::new();
    for case in &cases {
        let placed = placed(case.clone());
        let (method, args, answer) = sample(&placed);
        sampled.push(case["method"].as_str().expect("a method"));
        if let Some(fault) = fault(method, args, answer) {
            faults.push(format!("{method}: {fault}"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    for method in METHODS {
        let listed = UNSAMPLED.contains(&method.name);
        let has = sampled.contains(&method.name);
        assert!(
            has != listed,
            "{}: {}",
            method.name,
            if has {
                "has a sample now: take it off UNSAMPLED"
            } else {
                "has no sample: run `cargo xtask calls-corpus`, or list it in UNSAMPLED"
            }
        );
    }
}
