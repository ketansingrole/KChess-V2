//! The Lichess readers answer as the TypeScript suites recorded them: the domain's rules corpus
//! (`kchess-domain/tests/fixtures/rules-corpus.jsonl.gz`) holds their cases, which its own test
//! lists as `MOVED` here since the readers left the domain. This reads the same file and checks
//! each case against the digest recorded in it, as the domain's test does (`canonical`, `digest`):
//! the corpus is not copied or rewritten.

#![allow(
    clippy::disallowed_types,
    reason = "the corpus holds its arguments and answers as JSON"
)]

use std::io::Read;
use std::path::Path;

use kchess_readers::lichess::{error_detail, events};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The corpus's methods these readers answer, and how many cases it recorded of each.
const METHODS: [(&str, usize); 2] = [("validateOnlineEvent", 203), ("lichessError", 200)];

/// Argument `i`; JSON null stands for an argument that was not given.
fn arg(args: &[Value], i: usize) -> Option<&Value> {
    args.get(i).filter(|v| !v.is_null())
}

/// One recorded call, as the domain's corpus dispatcher answered it before the readers moved.
fn dispatch(method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "validateOnlineEvent" => match arg(args, 0) {
            None => Ok(Value::Null),
            Some(raw) => events::validate(raw).map(|event| event.unwrap_or(Value::Null)),
        },
        "lichessError" => match arg(args, 0).and_then(|response| response.get("status")) {
            Some(status) => Ok(json!({
                "status": status,
                "endpoint": arg(args, 2).and_then(Value::as_str).unwrap_or(""),
                "detail": error_detail(status.as_f64(), arg(args, 1)),
            })),
            None => Err("response.status must be a number".into()),
        },
        _ => Err(format!("unknown rules method {method}")),
    }
}

/// Answer one call, its arguments a JSON array, as JSON text.
fn call(method: &str, args: &str) -> Result<String, String> {
    let args: Vec<Value> = serde_json::from_str(args).map_err(|e| format!("serialization: {e}"))?;
    let answer = dispatch(method, &args)?;
    serde_json::to_string(&answer).map_err(|e| format!("serialization: {e}"))
}

/// An answer with sorted keys and fractions to 9 significant digits, as the corpus digests it.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Number(n) if !n.is_i64() && !n.is_u64() => {
            let x = n.as_f64().unwrap_or_default();
            if x.fract() == 0.0 {
                json!(x)
            } else {
                json!(format!("{x:.8e}").parse::<f64>().unwrap_or(x))
            }
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|k| (k.clone(), canonical(&map[k])))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// The first 16 hex digits of the SHA-256 of an answer's canonical JSON, or `e:` and the error.
fn digest(answer: &Result<String, String>) -> String {
    match answer {
        Ok(text) => {
            let text = serde_json::from_str::<Value>(text)
                .map_or_else(|_| text.clone(), |value| canonical(&value).to_string());
            Sha256::digest(text.as_bytes())
                .iter()
                .take(8)
                .map(|byte| format!("{byte:02x}"))
                .collect()
        }
        Err(message) => format!("e:{message}"),
    }
}

#[test]
fn the_lichess_readers_answer_as_recorded() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../kchess-domain/tests/fixtures/rules-corpus.jsonl.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let mut counts = METHODS.map(|(method, _)| (method, 0));
    let mut differ = Vec::new();
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let method = case["m"].as_str().unwrap();
        let Some(count) = counts.iter_mut().find(|(name, _)| *name == method) else {
            continue;
        };
        count.1 += 1;
        let args = case["a"].as_str().unwrap();
        let actual = digest(&call(method, args));
        if actual != case["d"] {
            differ.push(format!("{method} {args}: {} ≠ {actual}", case["d"]));
        }
    }
    assert_eq!(counts, METHODS, "the corpus's cases of each method");
    assert!(differ.is_empty(), "answers changed:\n{}", differ.join("\n"));
}
