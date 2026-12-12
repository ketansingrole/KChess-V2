use kchess_contracts::types::CloseAction;

pub fn keeps_running_with(action: CloseAction, tray: bool) -> bool {
    let background = match action {
        CloseAction::Background => true,
        CloseAction::Quit => false,
        CloseAction::Default => cfg!(target_os = "macos"),
    };
    background && (cfg!(target_os = "macos") || tray)
}

pub fn chosen(action: CloseAction) -> CloseAction {
    match action {
        CloseAction::Default if cfg!(target_os = "macos") => CloseAction::Background,
        CloseAction::Default => CloseAction::Quit,
        chosen => chosen,
    }
}

pub fn opens_at_login_here() -> bool {
    !kchess_host::app_store()
}
