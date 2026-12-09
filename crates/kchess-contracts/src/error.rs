//! What the core and its frontends share about failures and logging: a core error as it crosses
//! to a frontend (a message, whether it was a cancellation, its kind and the cause behind it for
//! the log), and the level of a log line. Frontends that only talk to the core use these without
//! depending on `kchess-core`.

use std::fmt;
use std::sync::Arc;

/// How serious a log line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
}

pub use kchess_domain::misc::constants::ErrorKind;

/// A failure of the core's, as a person is told it and as the log keeps it.
///
/// In the process that made it, the error behind it is kept too (`with_cause`, `caused_by`) and
/// reached through [`std::error::Error::source`], so a caller can still ask what it was (an I/O
/// error's kind, SQLite's code). It never crosses to another process: what crosses is `detail`,
/// that error written out with its own causes, so two errors that read the same compare equal
/// whether or not one still holds its source.
#[derive(Debug, Clone)]
pub struct CoreError {
    /// What a person is told: plain words, never a status, an endpoint or a response body.
    pub message: String,
    pub aborted: bool,
    pub kind: Option<ErrorKind>,
    /// What only the log is told: the low-level failure behind `message`, such as SQLite's or the
    /// file system's own words. It is never shown to a person, but it crosses to a frontend with
    /// the rest (`kchess_client::protocol::Answer`) so the app's and the CLI's logs keep it; the
    /// core logs it too when a call fails with one (`CoreApi::failed`). `{:#}` writes the error
    /// with it, as a log line does.
    pub detail: Option<String>,
    /// The error behind this one, in this process alone (`source()`): never written to the wire,
    /// and not compared.
    cause: Option<Arc<dyn std::error::Error + Send + Sync + 'static>>,
}

/// Errors are equal when they read the same: the in-process cause is not compared, so an error
/// that crossed from another process (without it) equals the one that was sent.
impl PartialEq for CoreError {
    fn eq(&self, other: &CoreError) -> bool {
        self.message == other.message
            && self.aborted == other.aborted
            && self.kind == other.kind
            && self.detail == other.detail
    }
}

impl Eq for CoreError {}

impl CoreError {
    pub fn new(message: impl Into<String>) -> CoreError {
        CoreError {
            message: message.into(),
            aborted: false,
            kind: None,
            detail: None,
            cause: None,
        }
    }

    pub fn aborted(message: impl Into<String>) -> CoreError {
        CoreError {
            message: message.into(),
            aborted: true,
            kind: None,
            detail: None,
            cause: None,
        }
    }

    #[must_use]
    pub fn with_kind(mut self, kind: ErrorKind) -> CoreError {
        self.kind = Some(kind);
        self
    }

    /// This error with the low-level failure behind it, for the log alone. A cause that has a
    /// cause of its own (a `CoreError` with its detail, an error chain) keeps it: the cause is
    /// written as a log line writes it (`{:#}`).
    #[must_use]
    pub fn with_detail(mut self, detail: impl std::fmt::Display) -> CoreError {
        self.detail = Some(format!("{detail:#}"));
        self
    }

    /// This error with `cause`, the error behind it, kept: its words and those of every error
    /// beneath it go to the log (`detail`), and the error itself stays reachable in this process
    /// through `source()`. Prefer it to `with_detail` whenever the cause is an error.
    #[must_use]
    pub fn with_cause(
        mut self,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> CoreError {
        self.detail = Some(chain(&cause));
        self.cause = Some(Arc::new(cause));
        self
    }

    /// This error with another message, its kind, cancellation and cause kept.
    #[must_use]
    pub fn with_message(mut self, message: impl Into<String>) -> CoreError {
        self.message = message.into();
        self
    }

    /// A low-level failure with what was being attempted: `message` is what a person is told, in
    /// plain words ("Could not save the games."), and `err` goes to the log alone (`detail`).
    /// Use it at `map_err` sites when the cause is only text; an error is `caused_by`.
    pub fn wrap(message: impl Into<String>, err: impl std::fmt::Display) -> CoreError {
        CoreError::new(message).with_detail(err)
    }

    /// A low-level failure with what was being attempted, the error behind it kept
    /// (`with_cause`): `message` is what a person is told, in plain words ("Could not save the
    /// games."), and `cause` is the log's and stays reachable through `source()`. Use it at
    /// `map_err` sites, so the person reads what failed and the log reads why.
    pub fn caused_by(
        message: impl Into<String>,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> CoreError {
        let mut message = message.into();
        if let Some(reason) = file_system_reason(&cause)
            && !message.contains(reason)
        {
            message.push(' ');
            message.push_str(reason);
        }
        CoreError::new(message).with_cause(cause)
    }

    /// This error with a failed `ROLLBACK` added to its cause, so the log that reports the error
    /// also shows the connection may still be inside the transaction. The person is told what
    /// failed, as before.
    #[must_use]
    pub fn with_rollback_failure(self, rollback: impl std::fmt::Display) -> CoreError {
        self.with_failed_step("rollback", rollback)
    }

    /// This error with the failure of `step`, taken to undo or clean up after it, added to its
    /// cause: the log that reports the error also shows what it left behind. The person is told
    /// what failed, as before.
    #[must_use]
    pub fn with_failed_step(mut self, step: &str, failure: impl std::fmt::Display) -> CoreError {
        let failed = format!("{step} failed: {failure:#}");
        self.detail = Some(match self.detail.take() {
            Some(detail) => format!("{detail}; {failed}"),
            None => failed,
        });
        self
    }
}

/// `{}` is what a person is told, the message alone; `{:#}` is what a log line says, the message
/// with the cause behind it: `"{message} ({detail})"`.
impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        match &self.detail {
            Some(detail) if f.alternate() => write!(f, " ({detail})"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for CoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn std::error::Error + 'static))
    }
}

/// `error` as the log writes it: its own words as a log line writes them (`{:#}`), then the words
/// of each error beneath it (`source()`) that they do not already hold, joined by `": "`. A
/// `CoreError` beneath already writes its detail, and many errors repeat the one beneath them.
fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = format!("{error:#}");
    let mut next = error.source();
    while let Some(cause) = next {
        let words = format!("{cause:#}");
        if !words.is_empty() && !text.contains(&words) {
            text.push_str(": ");
            text.push_str(&words);
        }
        next = cause.source();
    }
    text
}

pub fn file_system_reason(error: &(dyn std::error::Error + 'static)) -> Option<&'static str> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(io) = error.downcast_ref::<std::io::Error>() {
            if let Some(reason) = io_kind_reason(io.kind()) {
                return Some(reason);
            }
            if let Some(reason) = io.get_ref().and_then(|inner| file_system_reason(inner)) {
                return Some(reason);
            }
        }
        next = error.source();
    }
    None
}

fn io_kind_reason(kind: std::io::ErrorKind) -> Option<&'static str> {
    use std::io::ErrorKind;
    Some(match kind {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            "The disk is full. Free some space, then try again."
        }
        ErrorKind::PermissionDenied => {
            "KChess isn't allowed to use that file or folder. Check its permissions, or choose \
             another folder."
        }
        ErrorKind::ReadOnlyFilesystem => "That disk is read-only. Choose another folder.",
        ErrorKind::NotFound => "The file or folder isn't there: it may have been moved or deleted.",
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => {
            "Another program is using the file. Close it, then try again."
        }
        ErrorKind::FileTooLarge => "The file is too large for that disk. Choose another folder.",
        ErrorKind::InvalidFilename => "That name isn't allowed there. Choose another name.",
        ErrorKind::AlreadyExists => "A file with that name is already there. Choose another name.",
        _ => return None,
    })
}

pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_level_has_its_name() {
        assert_eq!(Level::Debug.name(), "debug");
        assert_eq!(Level::Info.name(), "info");
        assert_eq!(Level::Warn.name(), "warn");
        assert_eq!(Level::Error.name(), "error");
    }

    #[test]
    fn each_kind_reads_back_from_its_name() {
        let names: Vec<&str> = ErrorKind::ALL.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(
            names,
            [
                "offline",
                "timedOut",
                "rateLimited",
                "login",
                "refused",
                "notFound",
                "unavailable",
                "noEngine",
                "conflict",
                "elsewhere",
                "noPuzzleDatabase",
                "withheld",
                "damaged"
            ]
        );
        for &kind in ErrorKind::ALL {
            assert_eq!(ErrorKind::from_key(kind.as_str()), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        }
        assert_eq!(ErrorKind::from_key("OFFLINE"), None);
        assert_eq!(ErrorKind::from_key(""), None);
    }

    #[test]
    fn an_error_carries_its_message_cancellation_and_kind() {
        let plain = CoreError::new("No game");
        assert_eq!(plain.message, "No game");
        assert!(!plain.aborted);
        assert_eq!(plain.kind, None);

        let aborted = CoreError::aborted("Stopped");
        assert_eq!(aborted.message, "Stopped");
        assert!(aborted.aborted);
        assert_eq!(aborted.kind, None);

        let kinded = CoreError::new("Lichess is busy").with_kind(ErrorKind::RateLimited);
        assert_eq!(kinded.kind, Some(ErrorKind::RateLimited));
        assert_eq!(kinded.message, "Lichess is busy");
    }

    /// A wrapped failure tells the person what failed in plain words; the low-level cause is the
    /// log's, and a failed rollback joins it there.
    #[test]
    fn a_wrapped_error_shows_plain_words_and_keeps_its_cause_for_the_log() {
        let error = CoreError::wrap(
            "Could not open the database.",
            "unable to open database file: /home/ann/.kchess/data.db",
        );
        assert_eq!(error.message, "Could not open the database.");
        assert_eq!(error.to_string(), "Could not open the database.");
        assert_eq!(
            error.detail.as_deref(),
            Some("unable to open database file: /home/ann/.kchess/data.db")
        );
        assert!(!error.aborted);
        assert_eq!(
            format!("{error:#}"),
            "Could not open the database. (unable to open database file: /home/ann/.kchess/data.db)"
        );

        let rolled = error.with_rollback_failure("database is locked");
        assert_eq!(rolled.message, "Could not open the database.");
        assert_eq!(
            rolled.detail.as_deref(),
            Some(
                "unable to open database file: /home/ann/.kchess/data.db; \
                 rollback failed: database is locked"
            )
        );
        let alone = CoreError::new("Could not save the games").with_rollback_failure("busy");
        assert_eq!(alone.message, "Could not save the games");
        assert_eq!(alone.detail.as_deref(), Some("rollback failed: busy"));
    }

    /// Wrapping a core error keeps the cause behind it: the log reads the whole chain.
    #[test]
    fn wrapping_a_core_error_keeps_its_cause() {
        let inner =
            CoreError::new("KChess's data file is damaged.").with_detail("file is not a database");
        let outer = CoreError::wrap("Could not copy the games.", inner);
        assert_eq!(outer.to_string(), "Could not copy the games.");
        assert_eq!(
            outer.detail.as_deref(),
            Some("KChess's data file is damaged. (file is not a database)")
        );
        assert_eq!(
            format!("{outer:#}"),
            "Could not copy the games. (KChess's data file is damaged. (file is not a database))"
        );
    }

    #[test]
    fn an_error_displays_as_its_message() {
        let error = CoreError::new("Not found").with_kind(ErrorKind::NotFound);
        assert_eq!(error.to_string(), "Not found");
        let boxed: Box<dyn std::error::Error> = Box::new(CoreError::new("boxed"));
        assert_eq!(boxed.to_string(), "boxed");
    }

    #[test]
    fn the_detail_is_for_the_log_and_never_shown() {
        let error = CoreError::new("KChess could not save its data.").with_detail("disk I/O error");
        assert_eq!(error.detail.as_deref(), Some("disk I/O error"));
        assert_eq!(error.to_string(), "KChess could not save its data.");
        assert_eq!(
            format!("{error:#}"),
            "KChess could not save its data. (disk I/O error)"
        );
        assert_eq!(CoreError::new("plain").detail, None);
        assert_eq!(format!("{:#}", CoreError::new("plain")), "plain");
    }

    /// An error with a cause of its own, as `std::io` or `rusqlite` give: its words, then its
    /// cause's.
    #[derive(Debug)]
    struct Outer(std::io::Error);

    impl fmt::Display for Outer {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("could not write the page")
        }
    }

    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    fn nested() -> Outer {
        Outer(std::io::Error::new(
            std::io::ErrorKind::StorageFull,
            "no space left",
        ))
    }

    /// A cause kept with `caused_by` is reachable through `source()`, down to the error beneath
    /// it, and the log's detail writes the whole chain.
    #[test]
    fn a_kept_cause_is_reachable_through_source() {
        use std::error::Error;
        let error = CoreError::caused_by("Could not save the games.", nested());
        assert_eq!(
            error.to_string(),
            "Could not save the games. The disk is full. Free some space, then try again."
        );
        assert_eq!(
            error.detail.as_deref(),
            Some("could not write the page: no space left")
        );
        let cause = error.source().expect("the cause is kept");
        assert_eq!(cause.to_string(), "could not write the page");
        let io = cause
            .source()
            .and_then(|beneath| beneath.downcast_ref::<std::io::Error>())
            .expect("the cause's own cause is kept");
        assert_eq!(io.kind(), std::io::ErrorKind::StorageFull);

        // A core error wrapped again keeps its own: the chain runs through it, and its detail is
        // not written twice.
        let outer = CoreError::caused_by("Could not copy the games.", error.clone());
        assert_eq!(
            outer.detail.as_deref(),
            Some(
                "Could not save the games. The disk is full. Free some space, then try again. \
                 (could not write the page: no space left)"
            )
        );
        let inner = outer.source().expect("the core error is kept");
        assert_eq!(
            inner.downcast_ref::<CoreError>(),
            Some(&error),
            "the wrapped error is the one given"
        );
        assert!(inner.source().and_then(Error::source).is_some());

        // A new message keeps the cause.
        let renamed = outer.with_message("Could not move the games.");
        assert!(renamed.source().is_some());
        assert_eq!(renamed.message, "Could not move the games.");

        assert!(CoreError::new("plain").source().is_none());
        assert!(CoreError::wrap("text alone", "cause").source().is_none());
    }

    /// The source is not compared: an error with the same words and none behind it (as one
    /// read back from the wire, `kchess_client::protocol::Answer`) equals it.
    #[test]
    fn an_error_without_its_source_equals_the_one_with_it() {
        use std::error::Error;
        let kept = CoreError::caused_by("Could not save the games.", nested())
            .with_kind(ErrorKind::Unavailable);
        let mut words = CoreError::new(kept.message.clone()).with_kind(ErrorKind::Unavailable);
        words.detail = kept.detail.clone();
        assert!(words.source().is_none());
        assert_eq!(words, kept);
        assert_ne!(words, kept.clone().with_message("Something else."));
    }

    #[test]
    fn a_file_system_cause_says_why_and_what_to_do() {
        use std::io::{Error as Io, ErrorKind as Kind};
        let told = |kind: Kind| CoreError::caused_by("Could not save the study.", Io::from(kind));
        assert_eq!(
            told(Kind::PermissionDenied).message,
            "Could not save the study. KChess isn't allowed to use that file or folder. Check its \
             permissions, or choose another folder."
        );
        assert_eq!(
            told(Kind::NotFound).message,
            "Could not save the study. The file or folder isn't there: it may have been moved or \
             deleted."
        );
        assert_eq!(
            told(Kind::ReadOnlyFilesystem).message,
            "Could not save the study. That disk is read-only. Choose another folder."
        );
        assert_eq!(
            told(Kind::ResourceBusy).message,
            "Could not save the study. Another program is using the file. Close it, then try again."
        );
        assert_eq!(told(Kind::Other).message, "Could not save the study.");
        assert_eq!(
            CoreError::caused_by("Could not save the study.", Io::other(nested())).message,
            "Could not save the study. The disk is full. Free some space, then try again."
        );
        assert_eq!(
            CoreError::caused_by("Could not save the study.", fmt::Error).message,
            "Could not save the study."
        );
        let said = "Could not save. The disk is full. Free some space, then try again.";
        assert_eq!(
            CoreError::caused_by(said, Io::from(Kind::StorageFull)).message,
            said
        );
        assert_eq!(
            file_system_reason(&Io::from(Kind::ConnectionRefused)),
            None,
            "a network failure is explained by its own message"
        );
    }
}
