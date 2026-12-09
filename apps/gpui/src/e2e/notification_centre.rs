//! The notification centre: an alert missed while KChess was in the background waits under the
//! bell in the top bar, which shows a dot until it is read; the panel opens it where it points,
//! and empties when cleared.

use gpui_kit::AppContext as _;
use gpui_kit::test::TestQueryExt as _;
use kchess_contracts::types::{NotificationEntry, NotificationKind};

use super::Harness;
use crate::notifications::{Outcome, centre};
use crate::pages::Page;

fn alerts_on(app: &mut Harness) {
    app.cx.update(|cx| {
        crate::settings::change(cx, |s| {
            s.frontend.notifications_enabled = true;
            s.frontend.notify_background = true;
            s.frontend.notify_active = true;
            s.frontend.notify_game_events = true;
        })
    });
}

fn entries(app: &mut Harness) -> Vec<NotificationEntry> {
    app.cx
        .update(|cx| centre::handle(cx).read(cx).entries().to_vec())
}

/// Wait until the centre holds `count` notifications, as the core answers.
fn wait_for_entries(app: &mut Harness, count: usize) -> Vec<NotificationEntry> {
    app.wait_for(&format!("{count} notifications"), |_, cx| {
        centre::handle(cx).read(cx).entries().len() == count
    });
    entries(app)
}

/// An alert while KChess is in the background: shown by the system, and kept unread.
fn missed(app: &mut Harness, title: &str) {
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx).deactivate_window();
    let outcome = app
        .cx
        .update(|cx| crate::notifications::desktop(NotificationKind::GameEvents, title, "", cx));
    assert_eq!(outcome, Outcome::System);
    app.cx
        .update_window(app.window, |_, window, _| window.activate_window())
        .expect("the window is open");
    app.cx.run_until_parked();
}

