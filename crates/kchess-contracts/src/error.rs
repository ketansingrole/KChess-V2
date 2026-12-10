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

use crate::said::{self, Said};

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
    pub said: Said,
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
    pub fn new(said: impl Into<Said>) -> CoreError {
        let said = said.into();
        CoreError {
            message: said.english(),
            said,
            aborted: false,
            kind: None,
            detail: None,
            cause: None,
        }
    }

    pub fn aborted(said: impl Into<Said>) -> CoreError {
        let said = said.into();
        CoreError {
            message: said.english(),
            said,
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
    pub fn with_message(mut self, said: impl Into<Said>) -> CoreError {
        self.said = said.into();
        self.message = self.said.english();
        self
    }

    /// A low-level failure with what was being attempted: `message` is what a person is told, in
    /// plain words ("Could not save the games."), and `err` goes to the log alone (`detail`).
    /// Use it at `map_err` sites when the cause is only text; an error is `caused_by`.
    pub fn wrap(said: impl Into<Said>, err: impl std::fmt::Display) -> CoreError {
        CoreError::new(said).with_detail(err)
    }

    /// A low-level failure with what was being attempted, the error behind it kept
    /// (`with_cause`): `message` is what a person is told, in plain words ("Could not save the
    /// games."), and `cause` is the log's and stays reachable through `source()`. Use it at
    /// `map_err` sites, so the person reads what failed and the log reads why.
    pub fn caused_by(
        said: impl Into<Said>,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> CoreError {
        let mut said = said.into();
        if let Some(reason) = file_system_reason(&cause)
            && !said.english().contains(&reason.english())
        {
            said = said::with_reason(said, reason);
        }
        CoreError::new(said).with_cause(cause)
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

impl CoreError {
    pub fn is_transient(&self) -> bool {
        !self.aborted
            && matches!(
                self.kind,
                Some(
                    ErrorKind::Offline
                        | ErrorKind::TimedOut
                        | ErrorKind::Unavailable
                        | ErrorKind::RateLimited
                )
            )
    }

    pub fn may_have_been_done(&self) -> bool {
        self.is_transient() && self.kind != Some(ErrorKind::RateLimited)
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

pub fn file_system_reason(error: &(dyn std::error::Error + 'static)) -> Option<Said> {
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

fn io_kind_reason(kind: std::io::ErrorKind) -> Option<Said> {
    use std::io::ErrorKind;
    Some(match kind {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => said::THE_DISK_IS_FULL,
        ErrorKind::PermissionDenied => said::KCHESS_ISNT_ALLOWED_TO_USE_THAT_FILE,
        ErrorKind::ReadOnlyFilesystem => said::THAT_DISK_IS_READ_ONLY,
        ErrorKind::NotFound => said::THE_FILE_OR_FOLDER_ISNT_THERE,
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => {
            said::ANOTHER_PROGRAM_IS_USING_THE_FILE
        }
        ErrorKind::FileTooLarge => said::THE_FILE_IS_TOO_LARGE_FOR_THAT,
        ErrorKind::InvalidFilename => said::THAT_NAME_ISNT_ALLOWED_THERE,
        ErrorKind::AlreadyExists => said::A_FILE_WITH_THAT_NAME_IS_ALREADY,
        _ => return None,
    })
}

pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn only_a_failure_for_now_is_transient_and_only_an_unanswered_one_may_have_been_done() {
        let transient = [
            ErrorKind::Offline,
            ErrorKind::TimedOut,
            ErrorKind::Unavailable,
            ErrorKind::RateLimited,
        ];
        for kind in ErrorKind::ALL.iter().copied() {
            let failed = CoreError::new(crate::said::Said::data("failed")).with_kind(kind);
            assert_eq!(failed.is_transient(), transient.contains(&kind), "{kind:?}");
            assert_eq!(
                failed.may_have_been_done(),
                transient.contains(&kind) && kind != ErrorKind::RateLimited,
                "{kind:?}"
            );
            let cancelled =
                CoreError::aborted(crate::said::Said::data("cancelled")).with_kind(kind);
            assert!(!cancelled.is_transient(), "{kind:?}");
            assert!(!cancelled.may_have_been_done(), "{kind:?}");
        }
        let unkinded = CoreError::new(crate::said::LICHESS_SENT_AN_UNREADABLE_RESPONSE);
        assert!(!unkinded.is_transient());
        assert!(!unkinded.may_have_been_done());
    }

    #[test]
    fn a_file_system_cause_says_why_and_what_to_do() {
        use std::io::{Error as Io, ErrorKind as Kind};
        let told = |kind: Kind| {
            CoreError::caused_by(crate::said::COULD_NOT_SAVE_THE_STUDY, Io::from(kind))
        };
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
            CoreError::caused_by(crate::said::COULD_NOT_SAVE_THE_STUDY, Io::other(nested()))
                .message,
            "Could not save the study. The disk is full. Free some space, then try again."
        );
        assert_eq!(
            CoreError::caused_by(crate::said::COULD_NOT_SAVE_THE_STUDY, fmt::Error).message,
            "Could not save the study."
        );
        let said = "Could not save. The disk is full. Free some space, then try again.";
        assert_eq!(
            CoreError::caused_by(Said::data(said), Io::from(Kind::StorageFull)).message,
            said
        );
        assert_eq!(
            file_system_reason(&Io::from(Kind::ConnectionRefused)),
            None,
            "a network failure is explained by its own message"
        );
    }
}
