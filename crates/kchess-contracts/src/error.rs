//! What the core and its frontends share about failures and logging: a core error as it crosses
//! to a frontend (a message, whether it was a cancellation, its kind and the cause behind it for
//! the log), and the level of a log line. Frontends that only talk to the core use these without
//! depending on `kchess-core`.

use std::fmt;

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

#[derive(Debug, Clone, PartialEq, Eq)]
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
}

impl CoreError {
    pub fn new(message: impl Into<String>) -> CoreError {
        CoreError {
            message: message.into(),
            aborted: false,
            kind: None,
            detail: None,
        }
    }

    pub fn aborted(message: impl Into<String>) -> CoreError {
        CoreError {
            message: message.into(),
            aborted: true,
            kind: None,
            detail: None,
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

    /// A low-level failure with what was being attempted: `message` is what a person is told, in
    /// plain words ("Could not save the games."), and `err` goes to the log alone (`detail`).
    /// Use it at `map_err` sites, so the person reads what failed and the log reads why.
    pub fn wrap(message: impl Into<String>, err: impl std::fmt::Display) -> CoreError {
        CoreError::new(message).with_detail(err)
    }

    /// This error with a failed `ROLLBACK` added to its cause, so the log that reports the error
    /// also shows the connection may still be inside the transaction. The person is told what
    /// failed, as before.
    #[must_use]
    pub fn with_rollback_failure(mut self, rollback: impl std::fmt::Display) -> CoreError {
        let rollback = format!("rollback failed: {rollback:#}");
        self.detail = Some(match self.detail.take() {
            Some(detail) => format!("{detail}; {rollback}"),
            None => rollback,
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

impl std::error::Error for CoreError {}

impl From<String> for CoreError {
    fn from(message: String) -> CoreError {
        CoreError::new(message)
    }
}

impl From<&str> for CoreError {
    fn from(message: &str) -> CoreError {
        CoreError::new(message)
    }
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
    fn an_error_displays_as_its_message_and_comes_from_text() {
        let error = CoreError::new("Not found").with_kind(ErrorKind::NotFound);
        assert_eq!(error.to_string(), "Not found");
        assert_eq!(CoreError::from("text"), CoreError::new("text"));
        assert_eq!(
            CoreError::from(String::from("owned")),
            CoreError::new("owned")
        );
        let boxed: Box<dyn std::error::Error> = Box::new(CoreError::new("boxed"));
        assert_eq!(boxed.to_string(), "boxed");
    }

    #[test]
    fn the_detail_is_for_the_log_and_never_shown() {
        let error = CoreError::new("KChess couldn't save its data.").with_detail("disk I/O error");
        assert_eq!(error.detail.as_deref(), Some("disk I/O error"));
        assert_eq!(error.to_string(), "KChess couldn't save its data.");
        assert_eq!(
            format!("{error:#}"),
            "KChess couldn't save its data. (disk I/O error)"
        );
        assert_eq!(CoreError::new("plain").detail, None);
        assert_eq!(format!("{:#}", CoreError::new("plain")), "plain");
    }
}
