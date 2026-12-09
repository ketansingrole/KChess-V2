//! KChess in the background: closing the window keeps it running or quits as chosen, the menu
//! bar or tray menu opens it again and answers what waits, and opening at login writes the
//! system's login entry.

use serde_json::json;

use super::Harness;
use crate::background::{menu_labels, pick};

/// The close choice's pills: Keep running, then Quit.
const KEEP_RUNNING: (&str, usize) = ("close-action", 0);
const QUIT: (&str, usize) = ("close-action", 1);

/// What the core keeps for a close choice: the platform's own is kept as the default.
fn stored(background: bool) -> serde_json::Value {
    let mac = cfg!(target_os = "macos");
    match (background, mac) {
        (true, true) | (false, false) => json!("default"),
        (true, false) => json!("background"),
        (false, true) => json!("quit"),
    }
}

/// Open Settings at the background rows, found from Search as a person would: they sit at the
/// foot of Notifications.
fn open_background_settings(app: &mut Harness) {
    app.press("secondary-k");
    app.type_text("#When you close the window");
    super::palette::wait_for_first(app, "When you close the window");
    app.press("enter");
}

/// Choose what closing the window does, from Settings → Notifications, and close Settings.
fn choose_close(app: &mut Harness, background: bool) {
    open_background_settings(app);
    app.click(if background { KEEP_RUNNING } else { QUIT });
    app.wait_for_saved("closeAction", stored(background));
    app.click("settings-close");
}

/// How many times KChess asked to quit: by its own choice, or by GPUI's once the last window
/// closed, which on Windows and Linux used to quit a KChess kept running in the tray.
fn quits(app: &mut Harness) -> usize {
    app.cx.quit_requests()
}

fn still_running_shown(app: &mut Harness) -> usize {
    app.cx
        .shown_system_notifications()
        .iter()
        .filter(|shown| shown.title.as_ref() == "KChess is still running")
        .count()
}

