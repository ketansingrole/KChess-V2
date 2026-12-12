pub use kchess_contracts::CoreEvent;
pub use kchess_contracts::error::Level;
pub use kchess_host::config::{Config, TestSwitches, TestVoiceModel};

pub trait Host: Send + Sync + 'static {
    fn log(&self, level: Level, scope: &str, message: &str);
    fn emit(&self, event: CoreEvent);
    fn emit_to(&self, connection: u64, event: CoreEvent) {
        let _ = connection;
        self.emit(event);
    }
    fn transport(&self) -> Option<std::sync::Arc<dyn crate::net::Transport>> {
        None
    }
    fn connectivity(&self) -> Option<std::sync::Arc<crate::connectivity::Connectivity>> {
        None
    }
}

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
    #[test]
    fn failures_are_logged_only_through_logged() {
        let found = crate::source_scan::lines_matching(&["host.rs"], |line| {
            line.contains("{method} failed {}")
        });
        assert!(found.is_empty(), "a logged of its own: {found:#?}");
    }
}
