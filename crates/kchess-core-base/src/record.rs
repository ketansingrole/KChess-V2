use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

pub(crate) const RECORD_CALLS: &str = "KCHESS_RECORD_CALLS";

static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();

fn file() -> Option<&'static Mutex<std::fs::File>> {
    FILE.get_or_init(|| {
        let folder = PathBuf::from(kchess_host::env::var(RECORD_CALLS)?);
        std::fs::create_dir_all(&folder).ok()?;
        let path = folder.join(format!("{}.jsonl", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(Mutex::new(file))
    })
    .as_ref()
}

pub fn on() -> bool {
    file().is_some()
}

pub fn answered(method: &str, args: &[Value], answer: &Value) {
    let Some(file) = file() else {
        return;
    };
    let line = json!({ "method": method, "args": args, "answer": answer });
    let mut file = crate::tasks::lock(file);
    writeln!(file, "{line}").ok();
}
