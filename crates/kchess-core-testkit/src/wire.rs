use std::path::{Path, PathBuf};

pub use serde::Serialize;

#[macro_export]
macro_rules! wire_recordings {
    () => {
        #[allow(unused_imports, reason = "each test binary uses part of the checks")]
        pub use $crate::wire::assert_recorded;

        #[allow(dead_code, reason = "each test binary uses part of the checks")]
        pub fn assert_wire(name: &str, answer: &impl $crate::wire::Serialize) {
            $crate::wire::assert_in(env!("CARGO_MANIFEST_DIR"), name, answer);
        }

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

fn recording(crate_dir: &str, name: &str) -> PathBuf {
    PathBuf::from(crate_dir)
        .join("tests/wire")
        .join(format!("{name}.json"))
}

pub fn assert_in(crate_dir: &str, name: &str, answer: &impl Serialize) {
    assert_recorded(&recording(crate_dir, name), name, answer);
}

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
