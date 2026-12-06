//! Running in the background as Settings chooses it: whether closing the last window keeps
//! KChess running, the close choice Settings shows, and whether this build can open at login.
//! The icon and the login entry themselves are the app's (`apps/gpui/src/background.rs`).

use kchess_contracts::types::CloseAction;

/// Whether closing the last window with `action` keeps KChess running, `tray` its icon shown:
/// as chosen, by default as the platform's apps do (macOS keeps them running), and on Windows
/// and Linux only while the icon shows it runs.
pub fn keeps_running_with(action: CloseAction, tray: bool) -> bool {
    let background = match action {
        CloseAction::Background => true,
        CloseAction::Quit => false,
        CloseAction::Default => cfg!(target_os = "macos"),
    };
    background && (cfg!(target_os = "macos") || tray)
}

/// The close choice Settings shows for `action`: the default as the platform takes it.
pub fn chosen(action: CloseAction) -> CloseAction {
    match action {
        CloseAction::Default if cfg!(target_os = "macos") => CloseAction::Background,
        CloseAction::Default => CloseAction::Quit,
        chosen => chosen,
    }
}

/// Whether this build can open at login: the App Store's sandbox keeps it from writing the
/// login entry.
pub fn opens_at_login_here() -> bool {
    !kchess_host::app_store()
}

#[cfg(test)]
mod tests {
    use super::{chosen, keeps_running_with};
    use kchess_contracts::types::CloseAction;

    /// Quit always quits; keeping running needs the icon on Windows and Linux, where nothing
    /// else would show KChess runs; by default macOS keeps running and the others quit.
    #[test]
    fn closing_keeps_running_only_where_something_shows_it() {
        assert!(!keeps_running_with(CloseAction::Quit, true));
        assert!(keeps_running_with(CloseAction::Background, true));
        let mac = cfg!(target_os = "macos");
        assert_eq!(keeps_running_with(CloseAction::Background, false), mac);
        assert_eq!(keeps_running_with(CloseAction::Default, true), mac);
        assert_eq!(keeps_running_with(CloseAction::Default, false), mac);
        assert_eq!(
            chosen(CloseAction::Default),
            if mac {
                CloseAction::Background
            } else {
                CloseAction::Quit
            }
        );
    }
}
