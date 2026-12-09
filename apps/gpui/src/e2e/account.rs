//! Settings → My accounts and what Lichess says of the account itself: its email address, kid
//! mode switched on Lichess, and its Lichess settings used in KChess once the changes are seen.
//! Each test reads what the app asked `fake_lichess`.

use super::Harness;
use super::fake_lichess::{self, ACCOUNT_EMAIL};
use serde_json::json;

/// Waits until a write starting with `start` reached Lichess.
fn wait_for_write(app: &mut Harness, lichess: &fake_lichess::Handle, start: &str) {
    app.wait_for(&format!("{start} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(start))
    });
}

/// Click `id` with the sign-in notifications closed: they cover the window's corner, and the
/// test's clock stands still, so they would not go on their own.
fn click(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::component::WindowExt as _;
    app.with_window(|window, cx| window.clear_notifications(cx));
    app.click(id);
}

