//! What the core needs from its host: somewhere to log, somewhere to send events, and its
//! configuration (`kchess_host::config`, which frontends write without depending on the core).

pub use kchess_contracts::CoreEvent;
pub use kchess_contracts::error::Level;
pub use kchess_host::config::{Config, TestSwitches, TestVoiceModel};

/// Host callbacks. They must not block: the core calls them from its worker threads.
pub trait Host: Send + Sync + 'static {
    /// One log line under a `[scope]`.
    fn log(&self, level: Level, scope: &str, message: &str);
    /// An event for the host to deliver.
    fn emit(&self, event: CoreEvent);
    /// An event for one client only (`crate::connection`): an analysis's updates, a watch's
    /// frames, a host request. A host with one client delivers it like any event.
    fn emit_to(&self, connection: u64, event: CoreEvent) {
        let _ = connection;
        self.emit(event);
    }
    /// What sends the core's requests in place of the network (`crate::net`): a simulation's.
    /// `None`, the network.
    fn transport(&self) -> Option<std::sync::Arc<dyn crate::net::Transport>> {
        None
    }
}

/// Logs that `what`'s `method` failed, as a warning under `scope`: "Game database import failed
/// …". The person is told `error.message` by whoever called; the log keeps which call it was.
pub fn log_failure(
    host: &dyn Host,
    scope: &str,
    what: &str,
    method: &str,
    error: &kchess_contracts::error::CoreError,
) {
    host.log(
        Level::Warn,
        scope,
        &format!("{what} {method} failed {}", error.message),
    );
}

/// `result`, its failure logged first (`log_failure`): a service's calls pass their answers
/// through it, so every failure reaches the log once, worded one way.
pub fn logged<T>(
    host: &dyn Host,
    scope: &str,
    what: &str,
    method: &str,
    result: kchess_contracts::error::Result<T>,
) -> kchess_contracts::error::Result<T> {
    if let Err(error) = &result {
        log_failure(host, scope, what, method, error);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_host::TestHost;
    use kchess_contracts::error::CoreError;

    /// A failure is logged with what failed and which call; an answer passes untouched.
    #[test]
    fn a_failure_is_logged_with_its_call() {
        let host = TestHost::new();
        assert_eq!(
            logged(&*host, "gamedb", "Game database", "list", Ok(3)),
            Ok(3)
        );
        assert!(host.logs().is_empty());
        let failed = logged::<()>(
            &*host,
            "gamedb",
            "Game database",
            "list",
            Err(CoreError::new("No room.")),
        );
        assert_eq!(failed, Err(CoreError::new("No room.")));
        assert_eq!(
            host.logs(),
            ["warn [gamedb] Game database list failed No room."]
        );
    }

    /// One `logged`: the game databases and the puzzles each wrote their own, the same but for
    /// their words. A service's `logged` names its scope and calls this one.
    #[test]
    fn failures_are_logged_only_through_logged() {
        let found = crate::source_scan::lines_matching(&["host.rs"], |line| {
            line.contains("{method} failed {}")
        });
        assert!(found.is_empty(), "a logged of its own: {found:#?}");
    }
}
