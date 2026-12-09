//! The Lichess pages with no account while Lichess cannot be reached: each shows what it can
//! without one, and asks to connect only when an action needs an account.

use super::Harness;
use crate::pages::Page;

/// Open a page, with the computer taken to be on a network or off it (what the machine running
/// the test says would change the pages).
fn open(cx: &mut gpui_kit::TestAppContext, label: &str, online: bool) -> Harness {
    let mut app = Harness::start(cx);
    app.set_online(online);
    app.open(label);
    app
}

/// Follow `name` from the Following page. Following waits while the accounts are busy, as they
/// are with signing in's first sync, so Enter waits for it too.
pub(super) fn follow(app: &mut Harness, name: &str) {
    app.wait_for_app("the accounts to settle", |cx| {
        !crate::accounts::handle(cx).read(cx).busy
    });
    app.click_label("Lichess username to follow");
    app.type_text(name);
    app.press("enter");
}

