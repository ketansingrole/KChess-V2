//! The engine services' surroundings, which the engine services' tests and `kchess-core`'s share:
//! the scripted engine's commands (`fake_engine!`), the engine hub, scheduler and locations, the
//! fake engine's command log, the real engines the ignored tests run, and the review queue's
//! (`reviews`).
//!
//! The scripted engine is a program of the testing package (`kchess-core-engine`'s
//! `kchess-engine-fake-uci`, `kchess-core`'s `kchess-fake-uci`, both from `kchess-core-engine`'s
//! `tests/support/fake_uci.rs`): its path is known only as that package's tests are built
//! (`CARGO_BIN_EXE_<name>`), so the helpers that run it take it, and `fake_engine!` writes them
//! for the testing crate with its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use kchess_core_engine::engine::EngineContext;
use kchess_core_engine::engine::managed::Target;
use kchess_core_engine::engine::scheduler::Scheduler;
use kchess_core_engine::engine::status::EngineLocations;
use kchess_core_engine::engine::uci::EngineHub;
use tokio::process::Command;

pub use crate::host::{Recording, host};
pub use crate::waits::{UNTIL_LIMIT, until, wait_until};

pub mod reviews;

/// What `fake_engine!` names, so the testing crate needs no dependency of its own for it.
#[doc(hidden)]
pub mod expanded {
    pub use kchess_core_engine::engine::EngineContext;
    pub use kchess_core_engine::engine::scheduler::Scheduler;
    pub use tokio::process::Command;
}

/// `fake`, `fake_path`, `engine_copy` and `context` in the module it is written in, running the
/// scripted engine at `$path`: the testing package's `env!("CARGO_BIN_EXE_<name>")`. Two names,
/// so the two builds of it never write the same file in the target folder.
#[macro_export]
macro_rules! fake_engine {
    ($path:expr) => {
        /// The scripted engine as the package under test builds it from `fake_uci.rs`.
        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub const FAKE_UCI: &str = $path;

        /// A command that runs the scripted fake engine in `mode`.
        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn fake(
            mode: &str,
            log: Option<&::std::path::Path>,
        ) -> $crate::engines::expanded::Command {
            $crate::engines::fake_command(FAKE_UCI, mode, log)
        }

        /// The executable the fake engine is built as. Its path passes the engine checks, so
        /// requests can name it as their configured engine.
        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn fake_path() -> String {
            ::std::path::PathBuf::from(FAKE_UCI).display().to_string()
        }

        /// A copy of the fake engine in `dir` that runs in `mode` with no arguments, as the core
        /// starts a configured engine (`kchess_core_testkit::engines::copy_of`).
        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn engine_copy(dir: &::std::path::Path, mode: &str) -> String {
            $crate::engines::copy_of(FAKE_UCI, dir, mode)
        }

        /// An engine context whose engines are the fake engine in `mode`, logging to `log`.
        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn context(
            host: &::std::sync::Arc<$crate::engines::Recording>,
            scheduler: ::std::sync::Arc<$crate::engines::expanded::Scheduler>,
            mode: &str,
            log: &::std::path::Path,
        ) -> $crate::engines::expanded::EngineContext {
            $crate::engines::context_of(FAKE_UCI, host, scheduler, mode, log)
        }
    };
}

pub fn hub(host: &Arc<Recording>) -> EngineHub {
    EngineHub::new(host.clone())
}

/// A command that runs the scripted fake engine at `fake_uci` in `mode`.
pub fn fake_command(fake_uci: &str, mode: &str, log: Option<&Path>) -> Command {
    let mut command = Command::new(fake_uci);
    command.arg(mode);
    if let Some(log) = log {
        command.arg(log);
    }
    command
}

/// A copy of the fake engine at `fake_uci` in `dir` that runs in `mode` with no arguments, as the
/// core starts a configured engine. A copy rather than a shell script, so it runs on Windows too.
pub fn copy_of(fake_uci: &str, dir: &Path, mode: &str) -> String {
    let path = dir.join(format!("engine-{mode}{}", std::env::consts::EXE_SUFFIX));
    kchess_host::executables::copy_executable(Path::new(fake_uci), &path).expect("the engine copy");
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

/// An engine context whose engines are the fake engine at `fake_uci` in `mode`, logging to `log`.
pub fn context_of(
    fake_uci: &str,
    host: &Arc<Recording>,
    scheduler: Arc<Scheduler>,
    mode: &str,
    log: &Path,
) -> EngineContext {
    let mut ctx = EngineContext::new(host.clone(), Arc::new(hub(host)), scheduler, locations());
    let fake_uci = fake_uci.to_string();
    let mode = mode.to_string();
    let log = log.to_path_buf();
    ctx.command = Arc::new(move |_status| fake_command(&fake_uci, &mode, Some(&log)));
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
