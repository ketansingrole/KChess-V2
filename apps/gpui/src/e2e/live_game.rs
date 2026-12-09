//! A live Lichess game, against the stand-in (`fake_lichess`): moves go out once and answers come
//! back, the game's offers and endings show, and no help appears until it is over.

use super::fake_lichess::Handle;
use super::{Harness, game_sounds, hear_sounds};

/// Whether the app listens to `lichess`'s account on its own event stream: the lobby says that
/// stream is open, and Lichess is sending one with this login. Not how many streams opened: a
/// sign-in also starts the core's quiet watcher for the account, which on a slow machine opens
/// before the lobby takes the account over, so two open and the second is the app's.
fn listening(cx: &gpui_kit::App, lichess: &Handle) -> bool {
    let session = lichess.lock();
    session.listening > 0
        && crate::online::handle(cx)
            .read(cx)
            .lobby
            .as_ref()
            .is_some_and(|lobby| {
                lobby.account.eq_ignore_ascii_case(&session.username)
                    && lobby.phase == kchess_contracts::types::OnlinePhase::Connected
            })
}

/// Signed in by an earlier launch with a game under way, on its page.
pub(super) fn in_a_game(cx: &mut gpui_kit::TestAppContext) -> (Harness, Handle) {
    let (app, lichess) = Harness::signed_in(cx, true);
    let mut app = app.restart();
    app.open("Play on Lichess");
    app.find("online-abort");
    (app, lichess)
}

/// In the game with a move each played: from here it can be resigned rather than aborted.
pub(super) fn past_the_opening(cx: &mut gpui_kit::TestAppContext) -> (Harness, Handle) {
    let (mut app, lichess) = in_a_game(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4", "e5"]);
    lichess.lock().writes.clear();
    (app, lichess)
}

/// Whether a dialog is open over the page.
fn asking(app: &mut Harness) -> bool {
    use gpui_kit::component::WindowExt as _;
    app.with_window(|window, cx| window.has_active_dialog(cx))
}

/// Open a page as the sidebar does, without waiting for a dialog to close first.
fn show(app: &mut Harness, page: crate::pages::Page) {
    app.with_window(|window, cx| crate::shell::open(page, window, cx));
    app.settle();
}

fn writes(lichess: &Handle) -> Vec<String> {
    lichess.lock().writes.clone()
}

#[gpui_kit::test]
fn an_opponents_draw_offer_is_accepted_and_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    {
        let mut session = lichess.lock();
        session.draw_offered = true;
        session.changed();
    }
    app.click("draw-accept");
    app.find("online-analyse");
    assert_eq!(writes(&lichess), ["POST /api/board/game/E2eGame1/draw/yes"]);
}

#[gpui_kit::test]
fn a_game_under_way_comes_to_the_board_when_signing_in(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, true);
    app.open("Play on Lichess");
    app.find("online-abort");
}

/// Quick Pick offers the game's own actions: a draw offer goes to Lichess as the button sends
/// it, and resigning asks first there too.
#[gpui_kit::test]
fn quick_pick_offers_a_draw_and_resigns_after_asking(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(&format!(">{label}"));
        super::palette::wait_for_first(app, label);
        app.press("enter");
    };
    run(&mut app, "Offer draw");
    app.click("ok");
    app.wait_gone("ok");
    let offered = lichess.clone();
    app.wait_for("the draw offer to reach Lichess", move |_, _| {
        offered
            .lock()
            .writes
            .contains(&"POST /api/board/game/E2eGame1/draw/yes".to_string())
    });
    run(&mut app, "Resign");
    app.click("cancel");
    app.wait_gone("cancel");
    assert!(
        !writes(&lichess)
            .iter()
            .any(|write| write.ends_with("/resign")),
        "{:?}",
        writes(&lichess)
    );
    assert!(app.shows("online-resign"));

    // The board turns round from there as its button turns it.
    run(&mut app, "Flip board");
    app.wait_for("the board to turn round", |_, cx| {
        crate::online::handle(cx).read(cx).flipped
    });
    // F turns it back, as on every board.
    app.click(("move", 0usize));
    app.press("f");
    app.wait_for("the board to turn back", |_, cx| {
        !crate::online::handle(cx).read(cx).flipped
    });
}

/// How many of the opponent's lines the chat's bar counts unread.
fn unread(app: &mut Harness) -> usize {
    app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::online::OnlinePage>(cx)
            .expect("the page")
            .read(cx)
            .chat_unread_now(cx)
    })
}

/// The chat's lines on the board, by their text.
fn said(cx: &gpui_kit::App) -> Vec<Option<String>> {
    crate::online::handle(cx)
        .read(cx)
        .model()
        .chat
        .iter()
        .map(|line| line.text.clone())
        .collect()
}

/// `user` says `text` in the players' room, on Lichess: its game stream brings it to the board.
fn say(app: &mut Harness, lichess: &Handle, user: &str, text: &str) {
    let heard = app.with_window(|_, cx| said(cx).len());
    lichess.say(user, text);
    app.wait_for("the line on the board", |_, cx| said(cx).len() > heard);
}

