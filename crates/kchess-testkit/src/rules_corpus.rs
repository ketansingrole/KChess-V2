use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub fn path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/rules-corpus.jsonl.gz")
}

pub struct Case(Value);

impl Case {
    pub fn method(&self) -> &str {
        self.0["m"].as_str().unwrap_or_default()
    }

    pub fn args(&self) -> &str {
        self.0["a"].as_str().unwrap_or_default()
    }

    pub fn recorded(&self) -> &str {
        self.0["d"].as_str().unwrap_or_default()
    }

    pub fn differs(&self, actual: &str) -> Option<String> {
        (actual != self.recorded()).then(|| {
            format!(
                "{} {}: {} ≠ {actual}",
                self.method(),
                head(self.args()),
                self.recorded()
            )
        })
    }

    pub fn record(&mut self, digest: &str) {
        self.0["d"] = json!(digest);
    }
}

pub fn cases() -> io::Result<Vec<Case>> {
    let mut text = String::new();
    GzDecoder::new(File::open(path())?).read_to_string(&mut text)?;
    text.lines()
        .map(|line| {
            serde_json::from_str(line)
                .map(Case)
                .map_err(io::Error::other)
        })
        .collect()
}

pub fn write(cases: &[Case]) -> io::Result<()> {
    let mut out = GzEncoder::new(File::create(path())?, Compression::best());
    for case in cases {
        writeln!(out, "{}", case.0)?;
    }
    out.finish()?;
    Ok(())
}

pub fn digest(answer: &Result<String, String>) -> String {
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

fn head(args: &str) -> &str {
    let mut end = args.len().min(200);
    while !args.is_char_boundary(end) {
        end -= 1;
    }
    &args[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_cuts_arguments_between_characters() {
        let args = format!("{}…", "a".repeat(199));
        assert_eq!(head(&args), "a".repeat(199));
    }

    #[test]
    fn an_answer_digests_the_same_whatever_its_key_order_and_last_bits() {
        assert_eq!(
            digest(&Ok(r#"{"b":1,"a":0.30000000000000004}"#.into())),
            digest(&Ok(r#"{"a":0.3,"b":1}"#.into()))
        );
        assert_eq!(digest(&Err("no".into())), "e:no");
    }
}
