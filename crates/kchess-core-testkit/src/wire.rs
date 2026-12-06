//! What the core answers, byte for byte, as recorded: a method's answer is compared with the JSON
//! kept in the testing crate's `tests/wire/<name>.json`, so a change of its Rust type (a contract
//! type in place of `Value` or of a mirror) is shown to leave the bytes a frontend reads as they
//! were: field names and order, `null` against absent, and integers against `1.0`.
//!
//! One copy for the tests of every core crate, each comparing with its own `tests/wire`: a test
//! binary's `wire_recordings!()` gives it `assert_wire` and `assert_wire_steady` on its crate's
//! folder (`kchess-core-lichess`'s `tests/lichess/main.rs`, `kchess-core-engine`'s and
//! `kchess-core`'s `tests/support/mod.rs`, and `kchess-core-voice`'s `tests/voice/main.rs`).
//!
//! `KCHESS_WRITE_WIRE=1` (re)writes the recordings instead of comparing. Record before the change,
//! on the code being replaced, then change it and run the test again without the variable.

use std::path::{Path, PathBuf};

pub use serde::Serialize;

/// `assert_wire` and `assert_wire_steady` in the module it is written in, comparing with the
/// recordings in the `tests/wire` of the crate whose tests it is expanded in
/// (`CARGO_MANIFEST_DIR` as that crate is built), and `assert_recorded` for another crate's.
#[macro_export]
macro_rules! wire_recordings {
    () => {
        #[allow(unused_imports, reason = "each test binary uses part of the checks")]
        pub use $crate::wire::assert_recorded;

        /// `answer` as the core sends it, the same as the recording `name`.
        #[allow(dead_code, reason = "each test binary uses part of the checks")]
        pub fn assert_wire(name: &str, answer: &impl $crate::wire::Serialize) {
            $crate::wire::assert_in(env!("CARGO_MANIFEST_DIR"), name, answer);
        }

        /// `answer` as `assert_wire` compares it, the values at `paths` steadied
        /// (`kchess_core_testkit::wire::steadied`).
        #[allow(dead_code, reason = "each test binary uses part of the checks")]
        pub fn assert_wire_steady(
            name: &str,
            answer: &impl $crate::wire::Serialize,
            paths: &[&str],
        ) {
            $crate::wire::assert_in(
                env!("CARGO_MANIFEST_DIR"),
                name,
                &$crate::wire::steadied(answer, paths),
            );
        }
    };
}

/// The recording `name` of the crate whose folder is `crate_dir`.
fn recording(crate_dir: &str, name: &str) -> PathBuf {
    PathBuf::from(crate_dir)
        .join("tests/wire")
        .join(format!("{name}.json"))
}

/// `answer` as the core sends it, the same as the recording `name` of the crate whose folder is
/// `crate_dir` (`wire_recordings!` passes the testing crate's).
pub fn assert_in(crate_dir: &str, name: &str, answer: &impl Serialize) {
    assert_recorded(&recording(crate_dir, name), name, answer);
}

/// `answer` the same as the recording at `path`, which may be another crate's: `kchess-core`'s
/// tests read the Lichess service's (`kchess-core-lichess/tests/wire`).
pub fn assert_recorded(path: &Path, name: &str, answer: &impl Serialize) {
    let sent = serde_json::to_string(answer).expect("the answer is JSON");
    if kchess_host::env::var_os("KCHESS_WRITE_WIRE").is_some() {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder is made");
        std::fs::write(path, format!("{sent}\n")).expect("the recording is written");
        return;
    }
    let recorded = std::fs::read_to_string(path)
        .unwrap_or_else(|cause| panic!("no recording {}: {cause}", path.display()));
    assert_eq!(
        sent,
        recorded.trim_end_matches('\n'),
        "{name}: the answer's bytes changed"
    );
}

/// `answer` with the values that change from run to run (times, temporary paths) at `paths`
/// (`/`-separated keys, `*` for every item of a list) replaced by one of the same kind: a whole
/// number by `0`, a fractional one by `0.0`, a string by `"…"`.
pub fn steadied(answer: &impl Serialize, paths: &[&str]) -> serde_json::Value {
    let mut value = serde_json::to_value(answer).expect("the answer is JSON");
    for path in paths {
        let keys: Vec<&str> = path.split('/').collect();
        steady(&mut value, &keys);
    }
    value
}

fn steady(value: &mut serde_json::Value, keys: &[&str]) {
    use serde_json::{Value, json};
    match keys.split_first() {
        None => {
            let replaced = match &*value {
                Value::Number(n) if n.is_f64() => json!(0.0),
                Value::Number(_) => json!(0),
                Value::String(_) => json!("…"),
                _ => return,
            };
            *value = replaced;
        }
        Some((&"*", rest)) => {
            if let Value::Array(items) = value {
                for item in items {
                    steady(item, rest);
                }
            }
        }
        Some((key, rest)) => {
            if let Some(inner) = value.get_mut(*key) {
                steady(inner, rest);
            }
        }
    }
}
