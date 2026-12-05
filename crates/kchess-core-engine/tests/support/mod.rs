//! Helpers shared by the engine tests: the scripted engine (`fake_uci.rs`) and the engine
//! services' surroundings. `kchess-core`'s tests include this module by `#[path]` (its
//! `tests/support/mod.rs`), so there is one copy, and a change to it runs the tests of both crates.
// Each test binary uses part of what they share.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use kchess_core_engine::engine::EngineContext;
use kchess_core_engine::engine::managed::Target;
use kchess_core_engine::engine::scheduler::Scheduler;
use kchess_core_engine::engine::status::EngineLocations;
use kchess_core_engine::engine::uci::EngineHub;
use tokio::process::Command;

pub mod reviews;
// The tests' host lives with the store's tests, the waits with the Lichess service's and the wire
// recordings' check with the base's, which share them.
#[path = "../../../kchess-core-store/tests/support/host.rs"]
mod host;
#[path = "../../../kchess-core-lichess/tests/support/waits.rs"]
mod waits;
#[path = "../../../kchess-core-base/tests/support/wire.rs"]
pub mod wire;

#[allow(
    unused_imports,
    reason = "each test binary that includes this module uses part of it"
)]
pub use host::{Recording, host};
#[allow(
    unused_imports,
    reason = "each test binary that includes this module uses part of it"
)]
pub use waits::{UNTIL_LIMIT, until, wait_until};

/// The scripted engine as the package under test builds it from `fake_uci.rs`: this crate's
/// `kchess-engine-fake-uci`, or `kchess-core`'s `kchess-fake-uci` for its tests. Two names, so
/// the two builds of it never write the same file in the target folder.
const FAKE_UCI: &str = match (
    option_env!("CARGO_BIN_EXE_kchess-engine-fake-uci"),
    option_env!("CARGO_BIN_EXE_kchess-fake-uci"),
) {
    (Some(path), _) | (None, Some(path)) => path,
    (None, None) => panic!("the testing package builds no scripted engine"),
};

pub fn hub(host: &Arc<Recording>) -> EngineHub {
    EngineHub::new(host.clone())
}

/// A command that runs the scripted fake engine in `mode`.
pub fn fake(mode: &str, log: Option<&Path>) -> Command {
    let mut command = Command::new(FAKE_UCI);
    command.arg(mode);
    if let Some(log) = log {
        command.arg(log);
    }
    command
}

/// The executable the fake engine is built as. Its path passes the engine checks, so requests
/// can name it as their configured engine.
pub fn fake_path() -> String {
    PathBuf::from(FAKE_UCI).display().to_string()
}

/// A copy of the fake engine in `dir` that runs in `mode` with no arguments, as the core starts
/// a configured engine. A copy rather than a shell script, so it runs on Windows too.
pub fn engine_copy(dir: &Path, mode: &str) -> String {
    let path = dir.join(format!("engine-{mode}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(fake_path(), &path).expect("the engine copy");
    path.display().to_string()
}

/// The command log of an `engine_copy`: every line the engine received, once it has started.
pub fn copy_log(engine: &str) -> PathBuf {
    Path::new(engine).with_extension("log")
}

/// The lines the fake engine has received so far, in order.
pub fn received(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// A fresh log file name for a test.
pub fn log_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    std::env::temp_dir().join(format!(
        "kchess-engine-{name}-{}-{nanos}.log",
        std::process::id()
    ))
}

/// Engine locations that find nothing but the configured executable.
pub fn locations() -> EngineLocations {
    EngineLocations {
        managed_dir: std::env::temp_dir().join("kchess-no-managed-engine"),
        target: Target::current(),
        bundled: PathBuf::from("/nonexistent/kchess-bundled-stockfish"),
        variant: PathBuf::from("/nonexistent/kchess-fairy-stockfish"),
    }
}

/// A scheduler with `budget` engine threads, on battery power when `battery` is set.
pub fn scheduler(budget: usize, battery: bool) -> Arc<Scheduler> {
    Arc::new(Scheduler::with_budget(budget, move || battery))
}

/// An engine context whose engines are the fake engine in `mode`, logging to `log`.
pub fn context(
    host: &Arc<Recording>,
    scheduler: Arc<Scheduler>,
    mode: &str,
    log: &Path,
) -> EngineContext {
    let mut ctx = EngineContext::new(host.clone(), Arc::new(hub(host)), scheduler, locations());
    let mode = mode.to_string();
    let log = log.to_path_buf();
    ctx.command = Arc::new(move |_status| fake(&mode, Some(&log)));
    ctx
}

/// The engine at `variable`'s path: Stockfish (`KCHESS_ENGINE_PATH`, which CI fetches with `cargo
/// run -p kchess-core --example fetch_stockfish`) or Fairy-Stockfish
/// (`KCHESS_VARIANT_ENGINE_PATH`). The tests that call it are ignored unless the variable was set
/// when they were built (`build.rs`); set to a missing file, the test fails.
pub fn engine(variable: &str) -> PathBuf {
    let path = kchess_host::env::var_os(variable)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set {variable} to the engine"));
    assert!(
        path.is_file(),
        "{variable} names no file: {}",
        path.display()
    );
    path
}
