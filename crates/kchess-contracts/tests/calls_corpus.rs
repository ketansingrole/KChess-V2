#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kchess_contracts::core_api::{METHODS, check_arguments, reread_answer};
use serde_json::{Value, json};

const UNSAMPLED: &[&str] = &[];

fn corpus_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/calls_corpus.json")
}

fn sample(case: &Value) -> (&str, Vec<Value>, Value) {
    let method = case["method"].as_str().expect("a method");
    let args = case["args"].as_array().expect("arguments").clone();
    (method, args, case["answer"].clone())
}

fn crossed_as_text(value: &Value) -> Value {
    serde_json::from_str(&value.to_string()).expect("JSON reads back")
}

fn fault(method: &str, args: Vec<Value>, answer: Value) -> Option<String> {
    let checked = match check_arguments(method, args) {
        None => return Some("not a core method".into()),
        Some(Err(refused)) => return Some(format!("its arguments are refused: {refused}")),
        Some(Ok(checked)) => checked,
    };
    for again in [
        checked.clone(),
        crossed_as_text(&json!(checked)).as_array()?.clone(),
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
    match reread_answer(method, crossed_as_text(&answer)) {
        Some(Ok(read)) if read == answer => None,
        other => Some(format!("its answer read from text is {other:?}")),
    }
}

const PROFILE_PLACEHOLDER: &str = "{profile}";

fn scrubbed(value: Value) -> Value {
    match value {
        Value::String(text) if Path::new(&text).is_absolute() && names_a_path(&text) => {
            let name = Path::new(&text)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            Value::String(format!("{PROFILE_PLACEHOLDER}/{name}"))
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

fn placed(value: Value) -> Value {
    match value {
        Value::String(text) if text.starts_with(PROFILE_PLACEHOLDER) => {
            let folder = std::env::temp_dir();
            Value::String(text.replacen(PROFILE_PLACEHOLDER, &folder.display().to_string(), 1))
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

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Candidate {
    faulty: bool,
    size: usize,
    line: String,
}

fn is_core_method(method: &str) -> bool {
    METHODS.iter().any(|known| known.name == method)
}

fn smallest_reading_back_per_method(folder: &Path) -> BTreeMap<String, Value> {
    let mut chosen: BTreeMap<String, Candidate> = BTreeMap::new();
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
            if !is_core_method(method) {
                continue;
            }
            let candidate = Candidate {
                faulty: fault(method, args, answer).is_some(),
                size: line.len(),
                line,
            };
            if chosen.get(method).is_none_or(|kept| candidate < *kept) {
                chosen.insert(method.to_string(), candidate);
            }
        }
    }
    chosen
        .into_iter()
        .map(|(method, kept)| (method, serde_json::from_str(&kept.line).expect("a call")))
        .collect()
}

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
            is_core_method(method) && fault(method, args, answer).is_none()
        })
        .collect()
}

#[test]
fn every_method_reads_back_from_its_json() {
    if let Some(folder) = kchess_host::env::var("KCHESS_RECORD_CALLS")
        && kchess_host::env::var("KCHESS_WRITE_CORPUS").as_deref() == Some("1")
    {
        let mut chosen = smallest_reading_back_per_method(Path::new(&folder));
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
