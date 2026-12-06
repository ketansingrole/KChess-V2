//! Where the updater's log lines go. The app names its log once (`set`), before its first update
//! work, as it names its log to the design system (`kchess_ui::Logger`): the lines come from deep
//! in a download's retries and an install's cleanup, on the updater's own threads, and a sink
//! handed down through each of those calls would change every one of them for the same function.
//! Until one is set (this crate's tests), lines go to stderr as the app's log writes them there.

use std::io::Write as _;
use std::sync::OnceLock;

use kchess_contracts::Level;

/// Writes one line: its level, its scope and its message (`kchess_ui_app::log::write`).
pub(crate) type Sink = fn(Level, &str, &str);

static SINK: OnceLock<Sink> = OnceLock::new();

/// Send the updater's lines to `sink` from now on. The first sink set stays: the process has one
/// log.
pub fn set(sink: Sink) {
    SINK.get_or_init(|| sink);
}

pub(crate) fn write(level: Level, scope: &str, message: &str) {
    match SINK.get() {
        Some(sink) => sink(level, scope, message),
        // Not `eprintln!`: it panics when stderr is gone (a terminal closed under a running app).
        None => {
            writeln!(std::io::stderr(), "{} [{scope}] {message}", level.name()).ok();
        }
    }
}

/// A failure nobody returns is logged, with the file and line that dropped it, as the app's own
/// are (`kchess_ui_app::log::ResultExt`).
pub(crate) trait ResultExt<T> {
    /// The value, or `None` with the error logged as a warning: a failure the updater recovers
    /// from (a leftover file or folder).
    #[track_caller]
    fn warn_on_err(self) -> Option<T>;
}

impl<T, E: std::fmt::Display> ResultExt<T> for Result<T, E> {
    #[track_caller]
    fn warn_on_err(self) -> Option<T> {
        let at = std::panic::Location::caller();
        self.map_err(|error| {
            write(
                Level::Warn,
                "app",
                &format!("{error} (at {}:{})", at.file(), at.line()),
            )
        })
        .ok()
    }
}

/// Removing what may already be gone: its absence is success.
pub(crate) trait IoResultExt {
    /// `Ok` when the operation failed only because the file or folder is not there.
    fn ok_if_missing(self) -> std::io::Result<()>;
}

impl IoResultExt for std::io::Result<()> {
    fn ok_if_missing(self) -> std::io::Result<()> {
        match self {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}
