//! Calls as they crossed, for the corpus of samples that checks every method's arguments and
//! answer read back from their JSON (`kchess-contracts/tests/calls_corpus.rs`). Off unless
//! `KCHESS_RECORD_CALLS` names a folder: then each successful call is one line there, in a file
//! of this process's own, `{"method", "args", "answer"}`. `cargo xtask calls-corpus` runs the
//! test suites with it and keeps a sample of each method.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

/// The switch: the folder the calls are written to.
pub const RECORD_CALLS: &str = "KCHESS_RECORD_CALLS";

static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();

/// This process's file in the folder `KCHESS_RECORD_CALLS` names, or `None` when it is unset or
/// the file cannot be made (recording is a test aid: a call never fails for it).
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

/// Whether calls are recorded.
pub(crate) fn on() -> bool {
    file().is_some()
}

/// Notes a call that answered, when recording.
pub(crate) fn answered(method: &str, args: &[Value], answer: &Value) {
    let Some(file) = file() else {
        return;
    };
    let line = json!({ "method": method, "args": args, "answer": answer });
    let mut file = file
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // A sample lost is no failure of the call.
    writeln!(file, "{line}").ok();
}
