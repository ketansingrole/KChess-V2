//! Settings → My accounts and what Lichess says of the account itself: its email address, kid
//! mode switched on Lichess (which hides messages), and its Lichess settings used in KChess once
//! the changes are seen. Each test reads what the app asked `fake_lichess`.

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

/// A signed-in app has ended the sign-in's sync: its "Lichess games synced" toast, coming later,
/// took a test's click on a button under it (a team member's Remove, when calls ran slower).
/// Its answers late by `KCHESS_TEST_JITTER=20`, the sync still ran as the sign-in returned.
#[gpui_kit::test]
fn signing_in_ends_with_the_sign_ins_sync_over(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    let working = app.with_window(|_, cx| crate::accounts::handle(cx).read(cx).working());
    assert!(!working, "the sign-in's sync still runs");
}

/// The account's row shows its email address, and its kid mode switch turns kid mode on on
/// Lichess.
#[gpui_kit::test]
fn the_account_row_shows_its_email_and_switches_kid_mode(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open_settings("Accounts");
    app.wait_for("the account's email address", |_, cx| {
        crate::accounts::handle(cx)
            .read(cx)
            .details("Tester")
            .email
            .as_deref()
            == Some(ACCOUNT_EMAIL)
    });
    assert_eq!(app.find("account-kid-Tester").checked(), Some(false));
    click(&mut app, "account-kid-Tester");
    wait_for_write(&mut app, &lichess, "POST /api/account/kid?v=true");
    app.wait_for("kid mode on", |_, cx| {
        crate::accounts::handle(cx).read(cx).kid_mode(cx)
    });
    assert_eq!(app.find("account-kid-Tester").checked(), Some(true));
}

/// Use Lichess settings lists what would change and changes nothing until Apply.
#[gpui_kit::test]
fn lichess_settings_are_listed_then_applied(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open_settings("Accounts");
    click(&mut app, "account-prefs-Tester");
    app.find("ok");
    let pieces = app.with_window(|_, cx| crate::settings::frontend(cx).piece_set.clone());
    assert_eq!(pieces, "cburnett");
    app.click("ok");
    app.wait_for_saved("pieceSet", json!("merida"));
    app.wait_for_saved("boardTheme", json!("blue"));
    app.wait_for_saved("promotion", json!("queen"));
    app.wait_for_saved("coordinates", json!("outside"));
}

/// An account in kid mode on Lichess sends no messages: Players offers no Message.
#[gpui_kit::test]
fn kid_mode_hides_messages(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.connect_with("Tester", false, |session| session.kid = true);
    app.wait_for("kid mode read", |_, cx| {
        crate::accounts::handle(cx).read(cx).kid_mode(cx)
    });
    app.open("Players");
    app.with_window(|_, cx| {
        let page =
            crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("the Players page");
        page.update(cx, |page, cx| {
            page.show_profile(
                kchess_contracts::types::LichessUser {
                    username: "Rival".into(),
                    ..Default::default()
                },
                cx,
            )
        });
    });
    app.find("players-challenge");
    assert!(!app.shows("players-message"));
}
