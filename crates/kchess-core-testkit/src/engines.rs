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

#[doc(hidden)]
pub mod expanded {
    pub use kchess_core_engine::engine::EngineContext;
    pub use kchess_core_engine::engine::scheduler::Scheduler;
    pub use tokio::process::Command;
}

#[macro_export]
macro_rules! fake_engine {
    ($path:expr) => {
        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub const FAKE_UCI: &str = $path;

        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn fake(
            mode: &str,
            log: Option<&::std::path::Path>,
        ) -> $crate::engines::expanded::Command {
            $crate::engines::fake_command(FAKE_UCI, mode, log)
        }

        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn fake_path() -> String {
            ::std::path::PathBuf::from(FAKE_UCI).display().to_string()
        }

        #[allow(dead_code, reason = "each test binary uses part of the helpers")]
        pub fn engine_copy(dir: &::std::path::Path, mode: &str) -> String {
            $crate::engines::copy_of(FAKE_UCI, dir, mode)
        }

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

pub fn fake_command(fake_uci: &str, mode: &str, log: Option<&Path>) -> Command {
    let mut command = Command::new(fake_uci);
    command.arg(mode);
    if let Some(log) = log {
        command.arg(log);
    }
    command
}

pub fn copy_of(fake_uci: &str, dir: &Path, mode: &str) -> String {
    let path = dir.join(format!("engine-{mode}{}", std::env::consts::EXE_SUFFIX));
    kchess_host::executables::copy_executable(Path::new(fake_uci), &path).expect("the engine copy");
    path.display().to_string()
}

pub fn copy_log(engine: &str) -> PathBuf {
    Path::new(engine).with_extension("log")
}

pub fn received(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

pub fn log_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    std::env::temp_dir().join(format!(
        "kchess-engine-{name}-{}-{nanos}.log",
        std::process::id()
    ))
}

pub fn locations() -> EngineLocations {
    EngineLocations {
        managed_dir: std::env::temp_dir().join("kchess-no-managed-engine"),
        target: Target::current(),
        bundled: PathBuf::from("/nonexistent/kchess-bundled-stockfish"),
        variant: PathBuf::from("/nonexistent/kchess-fairy-stockfish"),
    }
}

pub fn scheduler(budget: usize, battery: bool) -> Arc<Scheduler> {
    Arc::new(Scheduler::with_budget(budget, move || battery))
}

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
