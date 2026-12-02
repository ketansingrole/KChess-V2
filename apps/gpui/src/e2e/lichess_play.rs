//! Play on Lichess beyond a seek, against the stand-in (`fake_lichess`): Lichess's computer from
//! the form, a game link made, copied and cancelled, a challenge opened by its link, time given
//! to the opponent and the bots online challenged.

use super::Harness;
use super::fake_lichess::{GAME_LINK, Handle};

fn writes(lichess: &Handle) -> Vec<String> {
    lichess.lock().writes.clone()
}

/// Wait until Lichess has been sent `write`.
fn wait_for_write(app: &mut Harness, lichess: &Handle, write: &str) {
    app.wait_for(&format!("{write:?} to reach Lichess"), |_, _| {
        writes(lichess).iter().any(|sent| sent == write)
    });
}

/// Click Accept on the first challenge, then wait until Lichess has been sent its accept. Windows
/// CI once waited 30 s with Accept still shown and no accept sent nor refused (run 46799733551),
/// so a timeout says whether the click started the accept and what the app still waits on.
fn accept_first_challenge(app: &mut Harness, lichess: &Handle, write: &str) {
    app.click(("challenge-accept", 0usize));
    app.wait_for_explained(
        &format!("{write:?} to reach Lichess"),
        |_, _| writes(lichess).iter().any(|sent| sent == write),
        |_, cx| {
            let online = crate::online::handle(cx).read(cx);
            let listed: Vec<&str> = online.challenges.iter().map(|c| c.id.as_str()).collect();
            format!(
                "accept in flight for {:?}; challenges listed {listed:?}; core calls unanswered {}; \
                 sent to Lichess {:?}",
                online.busy_challenge,
                cx.global::<crate::core::AppCore>().bridge.waiting(),
                writes(lichess),
            )
        },
    );
}

/// Lichess's computer is chosen as the opponent with its level: it is asked for as such, never
/// rated (the form hides the choice and a player to challenge), and its game comes to the board.
#[gpui_kit::test]
fn the_lichess_ai_is_played_from_the_form(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Play on Lichess");
    app.find(("online-rated", 0usize));
    app.click(("online-opponent", 1usize));
    app.click(("online-level", 4usize));
    assert_eq!(app.find(("online-level", 4usize)).selected(), Some(true));
    assert!(!app.shows(("online-rated", 0usize)));
    app.click("online-start");
    wait_for_write(
        &mut app,
        &lichess,
        "POST /api/challenge/ai level=5&clock.limit=900&clock.increment=10&color=random",
    );
    app.find("online-abort");
    // The computer takes no time given: "+15 seconds" is a player's.
    assert!(!app.shows("online-add-time"));
    assert!(
        !writes(&lichess)
            .iter()
            .any(|write| write.starts_with("POST /api/board/seek")),
        "{:?}",
        writes(&lichess)
    );
}

/// A game link takes the form's game; each of its three links is copied, and cancelling it asks
/// first, then withdraws it on Lichess.
#[gpui_kit::test]
fn a_game_link_is_made_copied_and_cancelled(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Play on Lichess");
    app.click("online-game-link");
    wait_for_write(
        &mut app,
        &lichess,
        "POST /api/challenge/open clock.limit=900&clock.increment=10&rated=false",
    );
    let url = format!("https://lichess.org/{GAME_LINK}");
    for (index, copied) in [
        url.clone(),
        format!("{url}?color=white"),
        format!("{url}?color=black"),
    ]
    .into_iter()
    .enumerate()
    {
        app.click(("online-link-copy", index));
        let read = app
            .cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert_eq!(read, copied);
    }
    // Asked first: Cancel in the dialog keeps the link.
    app.click("online-link-cancel");
    app.click("cancel");
    app.wait_gone("cancel");
    assert!(app.shows("online-link-cancel"));
    app.click("online-link-cancel");
    app.click("ok");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/challenge/{GAME_LINK}/cancel"),
    );
    app.find("online-game-link");
    assert!(!app.shows("online-link-cancel"));
}

/// A challenge's link pasted in KChess shows the challenge on Play on Lichess, where Accept
/// answers it. The account's own challenges, which Lichess lists without it, keep it: under
/// load the list read at start came back after it and hid it before Accept could be pressed.
#[gpui_kit::test]
fn a_pasted_challenge_link_shows_the_challenge_to_accept(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Puzzles");
    app.cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "https://lichess.org/Chal1234?color=black".into(),
        ));
    app.press("secondary-v");
    app.wait_for_page(crate::pages::Page::Online);
    app.find(("challenge-accept", 0usize));
    app.with_window(|_, cx| {
        crate::online::handle(cx).update(cx, |online, cx| {
            online.receive(
                &kchess_contracts::events::CoreEvent::ChallengesUpdate(Vec::new()),
                cx,
            )
        })
    });
    app.settle();
    accept_first_challenge(&mut app, &lichess, "POST /api/challenge/Chal1234/accept");
}

/// A challenge's plain link reads as a game's: Lichess has no game by it yet, so the challenge is
/// shown, and Accept answers it. It once ended at "That game is not on Lichess".
#[gpui_kit::test]
fn a_pasted_plain_link_with_no_game_shows_its_challenge(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Puzzles");
    app.cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "https://lichess.org/Chal1234".into(),
        ));
    app.press("secondary-v");
    app.wait_for_page(crate::pages::Page::Online);
    accept_first_challenge(&mut app, &lichess, "POST /api/challenge/Chal1234/accept");
}

/// "+15 seconds" gives the opponent time on Lichess, from the game's buttons and from Quick
/// Pick alike.
#[gpui_kit::test]
fn fifteen_seconds_go_to_the_opponent(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = super::live_game::in_a_game(cx);
    app.click("online-add-time");
    wait_for_write(&mut app, &lichess, "POST /api/round/E2eGame1/add-time/15");
    lichess.lock().writes.clear();
    app.press("secondary-k");
    app.type_text(">+15 seconds");
    super::palette::wait_for_first(&mut app, "+15 seconds");
    app.press("enter");
    wait_for_write(&mut app, &lichess, "POST /api/round/E2eGame1/add-time/15");
}

/// The bots online are listed with their ratings, and Challenge sends one the form's game.
#[gpui_kit::test]
fn a_bot_online_is_challenged(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Play on Lichess");
    app.click(("online-bot-challenge", 1usize));
    wait_for_write(&mut app, &lichess, "POST /api/challenge/E2eBot");
}
