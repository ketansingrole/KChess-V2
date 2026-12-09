//! What a crash leaves in the log, as Zed keeps its panics and crash reports: a panic's message,
//! where it happened and its backtrace, and on the next start a line saying the last run ended
//! without quitting (a native crash, a force quit, power lost), naming macOS's crash report.
//!
//! Each running app holds a lock on its own marker in the profile's `logs/` (`running-<session>`),
//! made at start and removed when it quits. A marker nobody holds is a run that ended without
//! quitting: the system releases a lock when its process ends, however it ends, so a second app
//! open on the same profile holds its marker and is never taken for a crash.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::SystemTime;

use kchess_contracts::Level;

use crate::log::{IoResultExt as _, ResultExt as _};

/// The marker of this run, removed when it quits.
static MARKER: Mutex<Option<Marker>> = Mutex::new(None);
const PREFIX: &str = "running-";

/// Log every panic in this process from now on, keeping the previous hook (stderr) as well. The
/// core logs its own panics where it runs; this is for an app whose core is the profile's service
/// (in an embedded core, the core's hook already sees the app's panics).
pub fn report_panics() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            crate::log::write(Level::Error, "panic", &describe(info));
            previous(info);
        }));
    });
}

/// The panic as Rust's own hook words it, then the backtrace.
fn describe(info: &std::panic::PanicHookInfo<'_>) -> String {
    let backtrace = std::backtrace::Backtrace::force_capture();
    format!("{}\n{backtrace}", kchess_host::panic_message(info))
}

/// Report the runs before this one that ended without quitting, then mark this one as running.
/// `version` is this app's, written in the marker for the next start to name.
pub fn watch(data_dir: &Path, version: &str) {
    let dir = data_dir.join("logs");
    for line in report_leftovers(&dir, crash_reports().as_deref()) {
        crate::log::write(Level::Warn, "diagnostics", &line);
    }
    if let Some(marker) = Marker::create(&dir, crate::log::session_id(), version).warn_on_err()
        && let Ok(mut current) = MARKER.lock()
    {
        *current = Some(marker);
    }
}

/// This run is quitting: its marker goes. Called as the quit begins, so a quit that outlasts the
/// time the system gives it is not taken for a crash.
pub(crate) fn closed() {
    let marker = MARKER.lock().ok().and_then(|mut current| current.take());
    if let Some(marker) = marker {
        marker.remove().warn_on_err();
    }
}

/// A run's marker, locked for as long as it runs.
struct Marker {
    file: File,
    path: PathBuf,
}

impl Marker {
    fn create(dir: &Path, session: &str, version: &str) -> std::io::Result<Marker> {
        let path = dir.join(format!("{PREFIX}{session}"));
        let mut file = File::create(&path)?;
        file.try_lock().map_err(std::io::Error::other)?;
        writeln!(file, "{version}")?;
        Ok(Marker { file, path })
    }

    fn remove(self) -> std::io::Result<()> {
        // Closed first: Windows removes no file that is open.
        drop(self.file);
        fs::remove_file(&self.path).ok_if_missing()
    }
}

/// One line for each marker in `dir` that no running app holds, which it removes; with the newest
/// crash report in `reports` written since that run started.
fn report_leftovers(dir: &Path, reports: Option<&Path>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let marked = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(PREFIX));
        if !marked {
            continue;
        }
        let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        // Held: another app is running on this profile.
        if file.try_lock().is_err() {
            continue;
        }
        let mut version = String::new();
        std::io::Read::read_to_string(&mut file, &mut version).warn_on_err();
        let started = file.metadata().and_then(|meta| meta.modified()).ok();
        drop(file);
        fs::remove_file(&path).ok_if_missing().warn_on_err();
        let version = version.trim();
        let version = if version.is_empty() { "?" } else { version };
        let mut line = format!("KChess {version} did not quit cleanly the last time it ran");
        if let Some(report) = reports
            .zip(started)
            .and_then(|(dir, at)| newest_report(dir, at))
        {
            line.push_str(&format!("; the system's crash report is {report}"));
        }
        lines.push(line);
    }
    lines
}

/// Where the system keeps crash reports: macOS's `~/Library/Logs/DiagnosticReports`.
fn crash_reports() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = kchess_host::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Logs/DiagnosticReports"))
}

/// The name of the newest KChess crash report in `dir` written at or after `since`.
fn newest_report(dir: &Path, since: SystemTime) -> Option<String> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let ours = name.starts_with("KChess") && name.ends_with(".ips");
            let written = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            (ours && written >= since).then_some((written, name))
        })
        .max()
        .map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The log, started once for the test process (whichever test starts it first): every line
    /// written goes to it.
    fn logged() -> String {
        static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        let dir = DIR.get_or_init(|| tempfile::tempdir().expect("a temporary folder"));
        crate::log::init(dir.path());
        crate::log::read().join("")
    }

}
