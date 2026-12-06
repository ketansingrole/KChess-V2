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

/// A downloaded update waits while a real-time game is on: no Restart to update in the top bar,
/// and restarting from Settings says the clock keeps running. A game against the computer or over
/// the board would be resumed, so only this asks so pointedly.
#[gpui_kit::test]
fn an_update_waits_for_the_live_game(cx: &mut gpui_kit::TestAppContext) {
    use crate::updates::{Phase, UpdatesHandle};
    let (mut app, _lichess) = in_a_game(cx);
    app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.phase = Phase::Downloaded;
            updates.version = Some("2026.10.20".into());
            cx.notify();
        });
    });
    app.tick();
    assert!(!app.shows("update-button"));
    let cost = app.with_window(|_, cx| crate::updates::view::restart_cost(cx));
    assert!(cost.is_some_and(|cost| cost.contains("clock keeps running")));
    app.click("online-abort");
    app.wait_for("the game to end", |_, cx| {
        !crate::online::handle(cx).read(cx).live_game_on()
    });
    app.find("update-button");
}

#[gpui_kit::test]
fn a_game_lichess_keeps_from_apps_is_offered_to_watch(cx: &mut gpui_kit::TestAppContext) {
    // A game started on another device that the Board API cannot play once opened Play on
    // Lichess on "Connection interrupted" with Lichess's 400 and a Reconnect that never worked.
    let (mut app, lichess) = Harness::signed_in(cx, true);
    // This launch's own game stream opens first: under load it once arrived after the count
    // below was reset, and was counted against the next launch.
    let first = lichess.clone();
    app.wait_for("this launch's game stream", move |_, _| {
        first.lock().board_streams > 0
    });
    {
        // From the next launch on, the game is one Lichess keeps from apps.
        let mut session = lichess.lock();
        session.elsewhere = true;
        session.board_streams = 0;
    }
    let mut app = app.restart();
    app.open("Play on Lichess");
    {
        use gpui_kit::test::TestWindowExt as _;
        app.wait_for("the game to be listed to watch", |window, _| {
            window
                .try_find(("ongoing-play", 0usize))
                .is_some_and(|button| button.label() == Some("Watch"))
        });
    }
    assert!(
        !app.shows("online-abort"),
        "the game is not taken to the board"
    );
    assert_eq!(lichess.lock().board_streams, 0);
    app.click(("ongoing-play", 0usize));
    assert_eq!(
        app.cx.update(|cx| crate::shell::current_page(cx)),
        Some(crate::pages::Page::Watch)
    );
}

/// When Lichess refuses the board stream of a game it listed as playable, the page says so in
/// Lichess's words, offers the game to watch and never a Reconnect that cannot work. Play cannot
/// go on, so it asks in a dialog; the panel keeps the same actions once the dialog is closed.
#[gpui_kit::test]
fn a_refused_game_offers_watching_instead_of_reconnecting(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    lichess.lock().board_refused = true;
    app.find("online-watch");
    assert!(!app.shows("online-reconnect"));
    assert!(app.shows("online-another"));
    app.find("ok");
    app.click("ok");
    assert_eq!(
        app.cx.update(|cx| crate::shell::current_page(cx)),
        Some(crate::pages::Page::Watch)
    );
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

/// The same refusal on launch, when the app resumes the game by itself: it once arrived before
/// the page was listening, and the board waited on a game that would never come. The page
/// opening and the refusal arrive in either order; the dialog asked only when the page came
/// first, and a test waiting for no dialog timed out on CI the other way round. Whichever comes
/// first, opening the game asks once, and the panel keeps the actions once it is closed.
#[gpui_kit::test]
fn a_game_refused_on_launch_offers_watching(cx: &mut gpui_kit::TestAppContext) {
    let (app, lichess) = Harness::signed_in(cx, true);
    lichess.lock().board_refused = true;
    let mut app = app.restart();
    show(&mut app, crate::pages::Page::Online);
    app.find("online-watch");
    app.wait_for("the dialog", |window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx)
    });
    app.click("cancel");
    app.wait_for("the dialog to close", |window, cx| {
        use gpui_kit::component::WindowExt as _;
        !window.has_active_dialog(cx)
    });
    assert!(!app.shows("online-reconnect"));
    // One loss asks once: back on the game, the panel says it.
    show(&mut app, crate::pages::Page::Dashboard);
    show(&mut app, crate::pages::Page::Online);
    app.find("online-watch");
    assert!(!asking(&mut app));
}

/// A refusal that comes before the game's page is opened is asked about when it is.
#[gpui_kit::test]
fn a_refusal_before_the_page_is_asked_about_when_it_opens(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    show(&mut app, crate::pages::Page::Dashboard);
    lichess.lock().board_refused = true;
    app.wait_for("the refusal", |_, cx| {
        crate::online::handle(cx).read(cx).phase == crate::online::Phase::Disconnected
    });
    assert!(!asking(&mut app), "not asked over another page");
    show(&mut app, crate::pages::Page::Online);
    app.find("online-watch");
    assert!(asking(&mut app), "asked once the game shows");
}

fn writes(lichess: &Handle) -> Vec<String> {
    lichess.lock().writes.clone()
}

#[gpui_kit::test]
fn a_move_goes_to_lichess_once_and_the_reply_comes_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4", "e5"]);
    assert_eq!(
        writes(&lichess),
        ["POST /api/board/game/E2eGame1/move/e2e4"]
    );
}

#[gpui_kit::test]
fn no_help_is_offered_until_the_game_is_over(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    assert!(!app.shows("online-analyse"));

    app.click("online-resign");
    app.click("ok");
    app.find("online-analyse");
    assert_eq!(writes(&lichess), ["POST /api/board/game/E2eGame1/resign"]);
    assert!(!app.shows("online-resign"));
}

#[gpui_kit::test]
fn resigning_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    app.click("online-resign");
    app.click("cancel");
    app.wait_gone("cancel");
    assert!(writes(&lichess).is_empty());
    assert!(app.shows("online-resign"));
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
fn an_opponents_draw_offer_can_be_declined_and_the_game_goes_on(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    {
        let mut session = lichess.lock();
        session.draw_offered = true;
        session.changed();
    }
    app.click("draw-decline");
    app.wait_gone("draw-accept");
    assert_eq!(
        writes(&lichess),
        ["POST /api/board/game/E2eGame1/draw/false"]
    );
    assert!(app.shows("online-abort"));
}

/// The game's buttons keep their places as offers come and go: Offer draw left the row while a
/// draw was offered, and Resign widened into its place, under the pointer that had just offered.
#[gpui_kit::test]
fn the_games_buttons_hold_still_as_offers_come_and_go(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    let ids = ["online-takeback", "online-draw", "online-resign"];
    let places =
        |app: &mut Harness| -> Vec<_> { ids.iter().map(|id| app.find(*id).bounds()).collect() };
    let before = places(&mut app);
    {
        let mut session = lichess.lock();
        session.draw_offered = true;
        session.changed();
    }
    app.find("draw-accept");
    assert_eq!(places(&mut app), before, "with a draw offered");
    // Off while the offer waits: it is answered above.
    assert_eq!(app.find("online-draw").disabled(), Some(true));
    app.click("draw-decline");
    app.wait_gone("draw-accept");
    {
        let mut session = lichess.lock();
        session.takeback_offered = true;
        session.changed();
    }
    app.find("takeback-accept");
    assert_eq!(places(&mut app), before, "with a takeback asked for");
}

#[gpui_kit::test]
fn an_opponents_takeback_request_is_answered(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    {
        let mut session = lichess.lock();
        session.takeback_offered = true;
        session.changed();
    }
    app.click("takeback-accept");
    app.wait_for_moves(&["e4"]);
    assert_eq!(
        writes(&lichess).last().map(String::as_str),
        Some("POST /api/board/game/E2eGame1/takeback/yes")
    );
}

#[gpui_kit::test]
fn a_game_lost_on_lichess_ends_here_too(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    {
        let mut session = lichess.lock();
        session.finished = Some("outoftime");
        session.winner = Some("black");
        session.changed();
    }
    app.find("online-analyse");
    assert!(!app.shows("online-abort"));
    assert!(writes(&lichess).is_empty());
}

#[gpui_kit::test]
fn a_game_without_moves_is_aborted(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    assert!(!app.shows("online-resign"));
    app.click("online-abort");
    app.find("online-new");
    assert_eq!(writes(&lichess), ["POST /api/board/game/E2eGame1/abort"]);
}

/// A game that starts while KChess is in the background comes to its board on the Online page,
/// and the system notification says so.
#[gpui_kit::test]
fn a_game_that_starts_comes_to_its_board_and_says_so(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.cx.update(|cx| {
        crate::settings::change(cx, |s| {
            s.frontend.notifications_enabled = true;
            s.frontend.notify_background = true;
        })
    });
    app.wait_for("the event stream to open", |_, cx| listening(cx, &lichess));
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx).deactivate_window();
    lichess.start_game();
    app.wait_for("the Online page", |_, cx| {
        crate::shell::current_page(cx) == Some(crate::pages::Page::Online)
    });
    app.find("online-abort");
    let told: Vec<(String, String)> = app
        .cx
        .shown_system_notifications()
        .iter()
        .map(|shown| (shown.title.to_string(), shown.body.to_string()))
        .collect();
    assert!(
        told.contains(&(
            "Game started".into(),
            "You are playing Opponent as white.".into()
        )),
        "{told:?}"
    );
}

#[gpui_kit::test]
fn a_game_under_way_comes_to_the_board_when_signing_in(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, true);
    app.open("Play on Lichess");
    app.find("online-abort");
}

#[gpui_kit::test]
fn signing_in_starts_listening_for_challenges(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.wait_for("the event stream to open", |_, cx| listening(cx, &lichess));
}

/// The app's own event stream follows the active account, and a connect does not open the
/// previous account's again. It did: the resume a connect starts reopened the stream the core
/// last kept, the old account's, before the app named the new one. The other accounts are still
/// followed by the core's quiet watchers (one per connected account), so counting streams cannot
/// tell that reopening from the old account's watcher: the lobby's own reports can.
#[gpui_kit::test]
fn switching_accounts_moves_the_event_stream(cx: &mut gpui_kit::TestAppContext) {
    use crate::core::{AppCore, ClientEvent, CoreEvent};
    use gpui_kit::AppContext as _;
    struct Lobbies {
        /// The account of each lobby report, in order.
        accounts: Vec<String>,
        _events: gpui_kit::Subscription,
    }

    let (mut app, first) = Harness::signed_in(cx, false);
    app.wait_for("the first account's stream", |_, cx| listening(cx, &first));
    let lobbies = app.cx.update(|cx| {
        let events = cx.global::<AppCore>().events.clone();
        cx.new(|cx| Lobbies {
            accounts: Vec::new(),
            _events: cx.subscribe(
                &events,
                |lobbies: &mut Lobbies, _, event: &ClientEvent, _| {
                    if let ClientEvent::Event(CoreEvent::OnlineLobby(lobby)) = event {
                        lobbies.accounts.push(lobby.account.clone());
                    }
                },
            ),
        })
    });
    let second = app.connect("Second", false);
    app.wait_for("the second account's stream", |_, cx| {
        listening(cx, &second)
    });
    let reported = app.cx.update(|cx| lobbies.read(cx).accounts.clone());
    assert!(
        reported.iter().all(|account| account == "Second"),
        "the old account's stream opened again: {reported:?}"
    );

    app.open("Play on Lichess");
    app.click_label("Account");
    app.settle();
    app.press("down");
    app.press("enter");
    app.wait_for("the first account's stream again", |_, cx| {
        listening(cx, &first)
    });
}

/// After two quick account switches, the first switch's call, answered last, opened its
/// account's stream over the second's.
#[gpui_kit::test]
fn the_latest_account_switch_keeps_the_event_stream(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, first) = Harness::signed_in(cx, false);
    app.wait_for("the first account's stream", |_, cx| listening(cx, &first));
    let second = app.connect("Second", false);
    app.wait_for("the second account's stream", |_, cx| {
        listening(cx, &second)
    });
    let switch = |account: String, cx: &mut gpui_kit::App| {
        crate::online::set_active_account(&account, cx);
        crate::online::handle(cx).update(cx, |online, cx| online.stay_connected(cx));
    };
    let first_name = first.lock().username.clone();
    let second_name = second.lock().username.clone();
    let early = app.hold_answers::<kchess_contracts::calls::JoinedTournaments>();
    app.cx.update(|cx| switch(first_name, cx));
    early.stop_holding();
    app.cx.update(|cx| switch(second_name, cx));
    app.settle();
    early.release();
    app.holds_for_a_while("the second account's stream", |_, cx| {
        listening(cx, &second)
    });
}

#[gpui_kit::test]
fn a_refreshed_login_brings_back_the_event_stream(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, expired) = Harness::signed_in(cx, false);
    app.wait_for("the event stream to open", |_, cx| listening(cx, &expired));
    expired.lock().revoked = true;
    app.wait_for("the app to stop syncing", |_, cx| {
        !crate::accounts::handle(cx).read(cx).working()
    });

    let refreshed = app.connect("Tester", false);
    app.wait_for("the event stream with the new login", |_, cx| {
        listening(cx, &refreshed)
    });
}

/// Crazyhouse games were refused as needing a piece-drop board. Now a captured pawn waits in
/// the pocket beside the player, and picking it and a square drops it, sent as `P@e3`.
#[gpui_kit::test]
fn a_crazyhouse_pawn_is_dropped_from_the_pocket(cx: &mut gpui_kit::TestAppContext) {
    let (app, lichess) = Harness::signed_in(cx, true);
    {
        let mut session = lichess.lock();
        session.variant = Some("crazyhouse");
        // White took on d5 and Black took back: each holds a pawn, White to move.
        session.moves = ["e2e4", "d7d5", "e4d5", "d8d5"].map(String::from).to_vec();
    }
    let mut app = app.restart();
    app.open("Play on Lichess");
    app.find("online-resign");
    app.find("pocket-White-Pawn");
    app.find("pocket-Black-Pawn");
    lichess.lock().writes.clear();

    app.click("pocket-White-Pawn");
    app.click_square("e3", true);
    app.wait_for("the drop to reach Lichess", |_, _| {
        !lichess.lock().writes.is_empty()
    });
    assert_eq!(
        writes(&lichess),
        ["POST /api/board/game/E2eGame1/move/P%40e3"]
    );
}

/// Quick Pick offers the game's own actions: a draw offer goes to Lichess as the button sends
/// it, and resigning asks first there too.
#[gpui_kit::test]
fn quick_pick_offers_a_draw_and_asks_before_resigning(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(&format!(">{label}"));
        super::palette::wait_for_first(app, label);
        app.press("enter");
    };
    run(&mut app, "Offer draw");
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

/// Help stays out of Quick Pick during the game; once it is over, Analyse there opens it.
#[gpui_kit::test]
fn a_finished_game_is_analysed_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (mut app, _lichess) = past_the_opening(cx);
    let listed = |app: &mut Harness| -> Vec<String> {
        app.press("secondary-k");
        app.type_text(">");
        super::palette::wait_for_first(app, "Zen mode");
        let labels = app.with_window(|window, _| {
            (0..8usize)
                .filter_map(|index| window.try_find(("palette-item", index)))
                .filter_map(|item| item.label().map(str::to_string))
                .collect()
        });
        app.press("escape");
        super::palette::wait_until_closed(app);
        labels
    };
    let playing = listed(&mut app);
    assert!(!playing.contains(&"Analyse".to_string()), "{playing:?}");
    app.click("online-resign");
    app.click("ok");
    app.find("online-analyse");
    let over = listed(&mut app);
    assert!(over.contains(&"New game".to_string()), "{over:?}");
    assert!(over.contains(&"Rematch".to_string()), "{over:?}");
    // While a rematch is being sent, Quick Pick cannot send another.
    app.with_window(|_, cx| {
        crate::online::handle(cx).update(cx, |online, cx| {
            online.busy = true;
            cx.notify();
        })
    });
    let sending = listed(&mut app);
    assert!(!sending.contains(&"Rematch".to_string()), "{sending:?}");
    app.with_window(|_, cx| {
        crate::online::handle(cx).update(cx, |online, cx| {
            online.busy = false;
            cx.notify();
        })
    });
    app.press("secondary-k");
    app.type_text(">Analyse");
    super::palette::wait_for_first(&mut app, "Analyse");
    app.press("enter");
    app.wait_for_page(crate::pages::Page::Analysis);
}

/// While a seek waits for an opponent, Quick Pick cancels it as the page's Cancel does.
#[gpui_kit::test]
fn a_seek_is_cancelled_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    use crate::online::Phase;
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Play on Lichess");
    // A real seek, so the core owns its phase. A phase the test set on the page alone was put
    // back by the core's next report (the ongoing games, the challenges) under a loaded run, and
    // Cancel seek never showed.
    app.click("online-start");
    app.wait_for("the seek", |_, cx| {
        writes(&lichess)
            .iter()
            .any(|write| write.starts_with("POST /api/board/seek"))
            && crate::online::handle(cx).read(cx).phase == Phase::Seeking
    });
    // The waiting card sits in the middle of the page, not pinned under its top edge.
    let page = app.find("online-page").bounds();
    let cancel = app.find("online-cancel").bounds();
    assert!(
        (cancel.center().y - page.center().y).abs() < gpui_kit::px(120.),
        "{cancel:?} {page:?}"
    );
    app.press("secondary-k");
    app.type_text(">Cancel seek");
    super::palette::wait_for_first(&mut app, "Cancel seek");
    app.press("enter");
    app.wait_for("the seek to end", |_, cx| {
        crate::online::handle(cx).read(cx).phase != Phase::Seeking
    });
}

/// The colour picked in the form is the one the seek asks Lichess for.
#[gpui_kit::test]
fn a_seek_asks_for_the_colour_picked(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Play on Lichess");
    app.click(("online-color", 2usize));
    assert_eq!(app.find(("online-color", 2usize)).selected(), Some(true));
    app.click("online-start");
    app.wait_for("a seek as Black", |_, _| {
        writes(&lichess).iter().any(|write| {
            write.starts_with("POST /api/board/seek") && write.ends_with("&color=black")
        })
    });
}

/// Settling lets the core's threads run while a call is unanswered, but does not wait for every
/// answer: a page may hold a call open on purpose, as this check does while Lichess holds it, and
/// waiting for it waited out the whole timeout.
#[gpui_kit::test]
fn settling_does_not_wait_for_a_call_held_open(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Tester", false, |session| session.hold_playing = true);
    app.open("Play on Lichess");
    let started = std::time::Instant::now();
    app.settle();
    let waiting = app
        .cx
        .read(|cx| cx.global::<crate::core::AppCore>().bridge.waiting());
    assert!(
        waiting > 0,
        "the check for a game in progress is still unanswered"
    );
    assert!(
        started.elapsed() < super::TIMEOUT / 3,
        "settled after {:?}",
        started.elapsed()
    );
    lichess.lock().hold_playing = false;
    app.find("online-start");
}

/// Signing in asks Lichess for a game in progress, and no seek goes out until it answers. A seek
/// begun first (Windows CI was slow enough to click Find opponent then) cut the check short, and
/// the check's end put the page back to its form while Lichess still held the seek, with no
/// Cancel seek.
#[gpui_kit::test]
fn a_seek_waits_for_the_check_for_a_game_in_progress(cx: &mut gpui_kit::TestAppContext) {
    use crate::online::Phase;
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Tester", false, |session| session.hold_playing = true);
    app.open("Play on Lichess");
    assert!(!app.shows("online-start"));
    // Quick pick's Play online, while Lichess has not answered.
    app.with_window(|window, cx| crate::pages::online::play(10., 0., false, window, cx));
    app.settle();
    assert_ne!(
        app.with_window(|_, cx| crate::online::handle(cx).read(cx).phase),
        Phase::Seeking
    );
    lichess.lock().hold_playing = false;
    app.find("online-start");
    // The page shows the check from the moment the app asks, not from the core's first report.
    let shown = app.with_window(|_, cx| {
        crate::online::account_connected(cx);
        crate::online::handle(cx).read(cx).phase
    });
    assert_eq!(shown, Phase::Disconnected);
    app.click("online-start");
    app.wait_for("the seek", |_, cx| {
        writes(&lichess)
            .iter()
            .any(|write| write.starts_with("POST /api/board/seek"))
            && crate::online::handle(cx).read(cx).phase == Phase::Seeking
    });
    assert_eq!(
        writes(&lichess)
            .iter()
            .filter(|write| write.starts_with("POST /api/board/seek"))
            .count(),
        1
    );
    app.find("online-cancel");
}

/// 2026-11-10, Windows CI (`a_seek_is_cancelled_from_quick_pick`): signing in asks Lichess for a
/// game in progress. When that check failed, the seek started after it was reported as a game to
/// reconnect to, and the page never showed it while it was open on Lichess.
#[gpui_kit::test]
fn a_seek_after_a_failed_check_for_a_game_shows(cx: &mut gpui_kit::TestAppContext) {
    use crate::online::Phase;
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Tester", false, |session| session.fail_check = true);
    app.wait_for("the check to fail", |_, _| lichess.lock().checked);
    app.open("Play on Lichess");
    app.click("online-start");
    app.wait_for("the seek", |_, cx| {
        writes(&lichess)
            .iter()
            .any(|write| write.starts_with("POST /api/board/seek"))
            && crate::online::handle(cx).read(cx).phase == Phase::Seeking
    });
    app.click("online-cancel");
    app.wait_for("the seek to end", |_, cx| {
        crate::online::handle(cx).read(cx).phase != Phase::Seeking
    });
}

/// A correspondence move cannot be taken back, so it waits on the board for Confirm (Return) and
/// can be cancelled (Esc) until then, as on Lichess; with the setting off it goes at once.
#[gpui_kit::test]
fn a_correspondence_move_waits_for_confirm(cx: &mut gpui_kit::TestAppContext) {
    let (app, lichess) = Harness::signed_in(cx, true);
    lichess.lock().correspondence = true;
    let mut app = app.restart();
    app.open("Play on Lichess");
    app.find("online-abort");
    // The game is announced as rapid, so it comes to the board, and only its record from the
    // board stream says correspondence: a move made before that record is sent at once (Windows
    // Stress, 2026-11-27).
    app.wait_for("the game's record", |_, cx| {
        crate::online::handle(cx).read(cx).correspondence()
    });

    app.click_square("e2", true);
    app.click_square("e4", true);
    app.find("move-confirm");
    app.click("move-cancel");
    app.wait_gone("move-confirm");

    app.click_square("e2", true);
    app.click_square("e4", true);
    app.find("move-confirm");
    app.press("escape");
    app.wait_gone("move-confirm");
    assert!(writes(&lichess).is_empty(), "{:?}", writes(&lichess));

    app.click_square("e2", true);
    app.click_square("e4", true);
    app.find("move-confirm");
    app.press("enter");
    app.wait_for_moves(&["e4", "e5"]);
    assert_eq!(
        writes(&lichess),
        ["POST /api/board/game/E2eGame1/move/e2e4"]
    );

    app.with_window(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.frontend.confirm_correspondence = false
        })
    });
    app.click_square("g1", true);
    app.click_square("f3", true);
    app.wait_for_moves(&["e4", "e5", "Nf3", "Nc6"]);
    assert!(!app.shows("move-confirm"));
}

/// Once a game is over, New opponent seeks the same kind of game against anyone, as on Lichess:
/// a seek, not a challenge to the last opponent, and the form is left as it was.
#[gpui_kit::test]
fn new_opponent_seeks_the_same_game_against_anyone(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = past_the_opening(cx);
    assert!(!app.shows("online-new-opponent"), "not during the game");
    let form = app
        .cx
        .update(|cx| crate::online::handle(cx).read(cx).form.clone());
    app.click("online-resign");
    app.click("ok");
    app.click("online-new-opponent");
    app.wait_for("a seek", |_, _| {
        writes(&lichess)
            .iter()
            .any(|write| write.starts_with("POST /api/board/seek"))
    });
    // The game's own 10+5, either colour.
    assert!(
        writes(&lichess)
            .contains(&"POST /api/board/seek time=10&increment=5&rated=false&color=random".into()),
        "{:?}",
        writes(&lichess)
    );
    assert!(
        !writes(&lichess)
            .iter()
            .any(|write| write.contains("/api/challenge/")),
        "{:?}",
        writes(&lichess)
    );
    assert_eq!(
        app.cx
            .update(|cx| crate::online::handle(cx).read(cx).form.clone()),
        form
    );
    // The seek is still on: the finished game was not announced again as the seek's game when
    // the seek reopened the event stream (it was, and taking it up cancelled the seek, sometimes
    // before it was even sent).
    app.settle();
    assert_eq!(
        app.cx.update(|cx| crate::online::handle(cx).read(cx).phase),
        crate::online::Phase::Seeking,
        "the seek was cancelled"
    );
}

/// A challenge received while KChess is in the background is a notification naming the
/// challenger and the game, with Accept and Decline: Decline answers it from the notification,
/// and Accept brings KChess forward on Play on Lichess.
#[cfg(any(windows, target_os = "linux"))]
#[gpui_kit::test]
fn a_challenge_is_answered_from_its_notification(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx).deactivate_window();
    let challenge = |id: &str| {
        serde_json::json!({
            "type": "challenge",
            "challenge": {
                "id": id,
                "status": "created",
                "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
                "destUser": { "id": "tester", "name": "Tester", "rating": 1500 },
                "variant": { "key": "standard", "name": "Standard" },
                "rated": true,
                "speed": "rapid",
                "timeControl": { "type": "clock", "limit": 600, "increment": 5 },
                "color": "white",
            },
            "compat": { "board": true },
        })
    };
    let shown = |app: &mut Harness, id: &str| {
        let tag = format!("challenge:{id}");
        app.wait_for_notification("the challenge's notification", |shown| {
            shown.tag.as_ref() == tag
        })
    };
    lichess.lock().events.push(challenge("Decline01"));
    let declined = shown(&mut app, "Decline01");
    assert_eq!(declined.title.as_ref(), "Bob (1700) challenges you");
    assert_eq!(declined.body.as_ref(), "10+5 · Standard · Rated");
    assert_eq!(
        declined
            .actions
            .iter()
            .map(|action| action.label.as_ref())
            .collect::<Vec<_>>(),
        ["Accept", "Decline"]
    );
    app.cx
        .simulate_system_notification_response(gpui_kit::SystemNotificationResponse {
            tag: declined.tag.clone(),
            action_id: Some("decline".into()),
        });
    app.wait_for("the decline to reach Lichess", |_, _| {
        writes(&lichess).contains(&"POST /api/challenge/Decline01/decline".to_string())
    });
    lichess.lock().events.push(challenge("Accept01"));
    let accepted = shown(&mut app, "Accept01");
    app.cx
        .simulate_system_notification_response(gpui_kit::SystemNotificationResponse {
            tag: accepted.tag.clone(),
            action_id: Some("accept".into()),
        });
    app.wait_for("the accept to reach Lichess", |_, cx| {
        crate::shell::current_page(cx) == Some(crate::pages::Page::Online)
            && writes(&lichess).contains(&"POST /api/challenge/Accept01/accept".to_string())
    });
}

/// A correspondence game's "your move" notification takes a typed move: one not legal there is
/// asked for again, a legal one comes back to confirm, and only Play sends it, once. A game no
/// longer on your move when Play is pressed is not played, nor one that came back to the same
/// position on your move a turn later.
#[cfg(any(windows, target_os = "linux"))]
#[gpui_kit::test]
fn a_correspondence_move_is_played_from_its_notification(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::SystemNotificationResponse;
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Tester", false, |lichess| {
        lichess.correspondence_turn = true
    });
    app.wait_for("the correspondence game", |_, cx| {
        crate::online::handle(cx)
            .read(cx)
            .ongoing
            .iter()
            .any(|game| game.game_id == "E2eCorr1")
    });
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx).deactivate_window();
    app.with_window(|_, cx| {
        let game = crate::online::handle(cx)
            .read(cx)
            .ongoing
            .iter()
            .find(|game| game.game_id == "E2eCorr1")
            .cloned()
            .expect("the game");
        crate::notifications::your_move(&game, cx);
    });
    let last = |app: &mut Harness| {
        app.cx.run_until_parked();
        app.cx
            .shown_system_notifications()
            .last()
            .cloned()
            .expect("a notification")
    };
    let answer = |app: &mut Harness, tag: &str, action: &str| {
        app.cx
            .simulate_system_notification_response(SystemNotificationResponse {
                tag: tag.to_string().into(),
                action_id: Some(action.to_string().into()),
            });
        app.cx.run_until_parked();
    };
    let asked = last(&mut app);
    assert_eq!(asked.tag.as_ref(), "move:Tester/E2eCorr1");
    assert_eq!(asked.title.as_ref(), "Your move against Opponent");
    assert_eq!(
        asked
            .actions
            .iter()
            .map(|a| a.id.as_ref())
            .collect::<Vec<_>>(),
        ["input:move", "open"]
    );
    answer(&mut app, "move:Tester/E2eCorr1", "input:move\nKe2");
    assert_eq!(last(&mut app).title.as_ref(), "Ke2 is not a legal move");
    // A typed move comes back to confirm once the core has read the game's turn.
    let confirmed = |app: &mut Harness, typed: &str| {
        let seen = app.cx.shown_system_notifications().len();
        answer(app, "move:Tester/E2eCorr1", &format!("input:move\n{typed}"));
        app.wait_for_notification_after("the confirmation", seen, |shown| {
            shown.tag.as_ref() == "confirm:Tester/E2eCorr1"
        })
    };
    let refused = |app: &mut Harness, why: &str| {
        let seen = app.cx.shown_system_notifications().len();
        answer(app, "confirm:Tester/E2eCorr1", "play");
        let shown = app.wait_for_notification_after("the move refused", seen, |shown| {
            shown.title.as_ref() == "e4 was not played"
        });
        assert_eq!(shown.body.as_ref(), why);
    };
    let confirm = confirmed(&mut app, "e4");
    assert_eq!(confirm.title.as_ref(), "Play e4 against Opponent?");
    assert!(writes(&lichess).is_empty(), "{:?}", writes(&lichess));
    // The game moved on before Play: nothing is sent.
    lichess.lock().correspondence_turn = false;
    refused(&mut app, "This game is no longer in progress.");
    assert!(writes(&lichess).is_empty(), "{:?}", writes(&lichess));
    // On your move again, at the same position a turn later: the confirmation from before that
    // turn is not played on this one.
    lichess.lock().correspondence_turn = true;
    confirmed(&mut app, "e4");
    lichess.lock().correspondence_moves = "g1f3 g8f6 f3g1 f6g8".to_string();
    refused(
        &mut app,
        "The game has moved on. Open it to see where it stands.",
    );
    assert!(writes(&lichess).is_empty(), "{:?}", writes(&lichess));
    // Typed, confirmed and played once.
    let confirm = confirmed(&mut app, "e2e4");
    assert_eq!(confirm.title.as_ref(), "Play e4 against Opponent?");
    answer(&mut app, "confirm:Tester/E2eCorr1", "play");
    app.wait_for("the move to reach Lichess", |_, _| {
        writes(&lichess) == ["POST /api/board/game/E2eCorr1/move/e2e4"]
    });
    app.wait_for_notification("the move confirmed", |shown| {
        shown.title.as_ref() == "Played e4 against Opponent"
    });
    // Play again on the same confirmation sends nothing more.
    answer(&mut app, "confirm:Tester/E2eCorr1", "play");
    assert_eq!(
        writes(&lichess),
        ["POST /api/board/game/E2eCorr1/move/e2e4"]
    );
}

/// Zen mode reaches a Lichess game: Z and the Zen button hide the sidebar there, as on a game
/// against the computer. Both lit up and left the sidebar in place.
#[gpui_kit::test]
fn zen_mode_hides_the_sidebar_in_a_lichess_game(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = in_a_game(cx);
    app.find("sidebar");
    app.press("z");
    app.wait_gone("sidebar");
    app.click("zen");
    app.find("sidebar");
    app.click("zen");
    app.wait_gone("sidebar");
}

/// A game lost on Lichess sounds as a loss, where every ending played the same notification.
#[gpui_kit::test]
fn a_lost_game_sounds_as_a_loss(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let (mut app, lichess) = in_a_game(cx);
    hear_sounds(&mut app);
    {
        let mut session = lichess.lock();
        session.finished = Some("outoftime");
        session.winner = Some("black");
        session.changed();
    }
    app.find("online-analyse");
    assert_eq!(game_sounds(&mut app), [Sound::Defeat]);
}

/// A draw agreed sounds as a draw.
#[gpui_kit::test]
fn an_agreed_draw_sounds_as_a_draw(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let (mut app, lichess) = in_a_game(cx);
    {
        let mut session = lichess.lock();
        session.draw_offered = true;
        session.changed();
    }
    app.find("draw-accept");
    hear_sounds(&mut app);
    app.click("draw-accept");
    app.find("online-analyse");
    assert_eq!(game_sounds(&mut app), [Sound::Draw]);
}

/// Going berserk in an arena sounds once Lichess has halved the clock.
#[gpui_kit::test]
fn going_berserk_sounds(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let (app, lichess) = Harness::signed_in(cx, true);
    lichess.lock().tournament = Some("arena1");
    let mut app = app.restart();
    app.open("Play on Lichess");
    hear_sounds(&mut app);
    app.click("online-berserk");
    app.wait_gone("online-berserk");
    assert_eq!(game_sounds(&mut app), [Sound::Berserk]);
}

/// The chat's bar counts the opponent's lines that came while it was closed; opening it reads
/// them, and they stay read once it closes, until another comes. The chat was marked read while
/// it was drawn; it is now as the lines come and as it opens.
#[gpui_kit::test]
fn the_chat_counts_what_came_while_it_was_closed(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = in_a_game(cx);
    app.find("chat-toggle");
    say(&mut app, &lichess, "Opponent", "Good luck");
    let me = app.with_window(|_, cx| crate::online::handle(cx).read(cx).account().to_string());
    say(&mut app, &lichess, &me, "You too");
    assert_eq!(unread(&mut app), 1, "the opponent's line, not mine");
    app.click("chat-toggle");
    assert_eq!(unread(&mut app), 0, "opened");
    say(&mut app, &lichess, "Opponent", "Have fun!");
    assert_eq!(unread(&mut app), 0, "seen as it came");
    app.click("chat-toggle");
    assert_eq!(unread(&mut app), 0, "closed, what was seen stays read");
    say(&mut app, &lichess, "Opponent", "Well played");
    assert_eq!(unread(&mut app), 1);
}

/// The lines said before the game's board stream opened come with the chat's read as it opens,
/// and count as unread. The game shows before its stream opens, and the stream's first message
/// reads the chat again: on Windows under Stress (2026-12-06) it came after
/// `the_chat_counts_what_came_while_it_was_closed` had said its lines, which the test had put on
/// the app's chat alone, and Lichess's answer, without them, rightly took them away. Lines are
/// said through the stand-in now, which keeps them as Lichess does.
#[gpui_kit::test]
fn lines_said_before_the_games_stream_opens_count_unread(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.wait_for("the event stream to open", |_, cx| listening(cx, &lichess));
    let me = lichess.lock().username.clone();
    lichess.say("Opponent", "Good luck");
    lichess.say(&me, "You too");
    lichess.start_game();
    app.find("chat-toggle");
    app.wait_for("the chat's read", |_, cx| said(cx).len() == 2);
    assert_eq!(unread(&mut app), 1, "the opponent's line, not mine");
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

/// The lines the stream brought after the chat was read, before Lichess answered the read, stay
/// once it answers without them. A game's chat is read as its stream starts; on Windows under
/// Stress (2026-12-05) the read answered after
/// `the_chat_counts_what_came_while_it_was_closed` had said its lines, and dropped them, as the
/// test put them on the chat without counting them heard, as the stream does.
#[gpui_kit::test]
fn lines_said_before_the_chats_read_answers_stay(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.wait_for("the event stream to open", |_, cx| listening(cx, &lichess));
    let read = app.hold_answers::<kchess_contracts::calls::OnlineChat>();
    lichess.start_game();
    app.find("online-abort");
    app.wait_for("the chat's read", |_, _| read.held() > 0);
    say(&mut app, &lichess, "Opponent", "Good luck");
    let me = app.with_window(|_, cx| crate::online::handle(cx).read(cx).account().to_string());
    say(&mut app, &lichess, &me, "You too");
    read.release();
    app.holds_for_a_while("the lines said before the read answered", |_, cx| {
        said(cx) == [Some("Good luck".into()), Some("You too".into())]
    });
}

/// A link to the account's game from another page, as Tournaments' Go to your game and a bulk
/// pairing's Open send one, opens Play on Lichess on that game: it streams it and shows it. It
/// panicked: the page opened itself again while following the link, inside its own update.
#[gpui_kit::test]
fn a_link_to_a_game_opens_it_on_play_on_lichess(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::CORRESPONDENCE_GAME;
    use kchess_ui_nav::link::{Link, follow};
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.with_window(|window, cx| follow(Link::OnlineGame(CORRESPONDENCE_GAME.into()), window, cx));
    app.wait_for_page(crate::pages::Page::Online);
    // The stand-in sends the correspondence game whole and ends its stream, so it shows with
    // its connection interrupted: the game asked for by id is the one on the board.
    app.wait_for("the linked game on the board", |_, cx| {
        crate::online::handle(cx).read(cx).id() == CORRESPONDENCE_GAME
    });
    app.find("chess-board");
}

/// A link followed while signing in's check for a game in progress is still out: opening the game
/// cancelled the check in the core, and the check's failure then put the page back to its form
/// (or the check, reaching the core first, cancelled the opening) (Linux stress, 2026-12-06,
/// `a_link_to_a_game_opens_it_on_play_on_lichess`). The game opens once the check answers.
#[gpui_kit::test]
fn a_link_followed_during_the_check_for_a_game_keeps_its_game(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::CORRESPONDENCE_GAME;
    use kchess_ui_nav::link::{Link, follow};
    let mut app = Harness::start(cx);
    let lichess = app.connect_with("Tester", false, |session| session.hold_playing = true);
    let mut app = app.synced();
    app.with_window(|window, cx| follow(Link::OnlineGame(CORRESPONDENCE_GAME.into()), window, cx));
    app.wait_for_page(crate::pages::Page::Online);
    app.settle();
    assert!(!lichess.lock().checked, "the check is still out");
    lichess.lock().hold_playing = false;
    app.wait_for("the linked game on the board", |_, cx| {
        crate::online::handle(cx).read(cx).id() == CORRESPONDENCE_GAME
    });
    app.wait_for("the check's answer", |_, cx| {
        lichess.lock().checked && !crate::online::handle(cx).read(cx).model().checking
    });
    app.settle();
    let (id, phase) = app.with_window(|_, cx| {
        let online = crate::online::handle(cx).read(cx);
        (online.id().to_string(), online.phase)
    });
    assert_eq!(id, CORRESPONDENCE_GAME);
    assert_ne!(phase, crate::online::Phase::Idle, "the form, not the game");
    app.find("chess-board");
}
