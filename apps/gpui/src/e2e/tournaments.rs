//! A Lichess tournament, signed in to the stand-in Lichess.

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

use super::Harness;
use super::fake_lichess::ARENA;

/// Return in the entry code joins the event with that code, as the Join button does.
#[gpui_kit::test]
fn return_in_the_entry_code_joins(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.with_window(|window, cx| crate::pages::tournaments::open_tournament(ARENA, window, cx));
    app.wait_for("the arena's Join button", |window, _| {
        window
            .try_find("tournament-join")
            .is_some_and(|join| join.disabled() != Some(true))
    });
    app.click_label("Tournament entry code");
    app.type_text("open-sesame");
    // Escape in the field leaves the event open.
    app.press("escape");
    assert!(app.shows("tournament-join"));
    app.press("enter");
    let joined = format!("POST /api/tournament/{ARENA}/join");
    app.wait_for("the join to reach Lichess", |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(&joined) && write.contains("password=open-sesame"))
    });
}

/// The entry code's eye button shows the code and hides it again, and is a full-size target
/// (GPUI Kit's own reveal button is 12 px).
#[gpui_kit::test]
fn the_entry_code_shows_and_hides(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _) = Harness::signed_in(cx, false);
    app.with_window(|window, cx| crate::pages::tournaments::open_tournament(ARENA, window, cx));
    app.find("tournament-join");
    let role = |app: &mut Harness| {
        app.with_window(|window, _| window.find_by_label("Tournament entry code").role())
    };
    assert_eq!(role(&mut app), Some(gpui_kit::Role::PasswordInput));
    let show = app.with_window(|window, _| window.find_by_label("Show tournament entry code"));
    assert!(f32::from(show.bounds().size.height) >= 24.);
    app.click_label("Show tournament entry code");
    assert_eq!(role(&mut app), Some(gpui_kit::Role::TextInput));
    app.click_label("Hide tournament entry code");
    assert_eq!(role(&mut app), Some(gpui_kit::Role::PasswordInput));
}

/// Escape goes back from an event to the list, as All tournaments does.
#[gpui_kit::test]
fn escape_goes_back_to_all_tournaments(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::tournaments::open_tournament(ARENA, window, cx));
    app.find("tournament-join");
    app.press("escape");
    app.wait_gone("tournament-join");
    app.find(("tournaments-filter", 0usize));
}

/// A tournament left before its details came: they arrive late, while another is open, and are
/// not shown as that one's (each tournament opened counts its requests from 1).
#[gpui_kit::test]
fn a_late_reply_for_another_tournament_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::{
        HELD_ARENA, HELD_ARENA_ASKED, HELD_ARENA_B, HELD_ARENA_B_ASKED, HELD_ARENA_B_RELEASED,
        HELD_ARENA_RELEASED,
    };
    use std::sync::atomic::Ordering;
    let mut app = Harness::start(cx);
    app.online();
    let shown = |app: &mut Harness| {
        app.with_window(|_, cx| {
            crate::shell::view::<crate::pages::tournaments::TournamentsPage>(cx)
                .and_then(|page| page.read(cx).shown_name())
        })
    };
    app.with_window(|window, cx| {
        crate::pages::tournaments::open_tournament(HELD_ARENA, window, cx)
    });
    app.wait_for("the first arena to be asked for", |_, _| {
        HELD_ARENA_ASKED.load(Ordering::SeqCst)
    });
    app.with_window(|window, cx| {
        crate::pages::tournaments::open_tournament(HELD_ARENA_B, window, cx)
    });
    // The first arena's details come while the second is open.
    HELD_ARENA_RELEASED.store(true, Ordering::SeqCst);
    app.wait_for("the second arena to be asked for", |_, _| {
        HELD_ARENA_B_ASKED.load(Ordering::SeqCst)
    });
    let mut frames = 0;
    app.wait_for("the first arena's reply to be handled", |_, _| {
        frames += 1;
        frames > 120
    });
    let late = shown(&mut app);
    HELD_ARENA_B_RELEASED.store(true, Ordering::SeqCst);
    assert_ne!(
        late.as_deref(),
        Some("Late Arena"),
        "the first arena shown as the second"
    );
    app.wait_for("the second arena's details", |_, cx| {
        crate::shell::view::<crate::pages::tournaments::TournamentsPage>(cx)
            .and_then(|page| page.read(cx).shown_name())
            .as_deref()
            == Some("Second Arena")
    });
}

/// Another window joined the open tournament: this one shows it joined too. It kept offering
/// Join until the page was opened again.
///
/// The page reads the joined tournaments as it opens and again as the arena's details come, before
/// the join; on a loaded machine those answers came after the read the join's change started, the
/// page showed them over it, and Join stayed (macOS CI, 2026-11-30).
#[gpui_kit::test]
fn a_tournament_joined_in_another_window_shows_joined_here(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls::{JoinTournament, JoinedTournaments};
    use kchess_contracts::check::{TournamentId, Username};
    use kchess_contracts::types::{ProfileArea, Reply, TournamentSystem};
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    let early = app.hold_answers::<JoinedTournaments>();
    app.with_window(|window, cx| crate::pages::tournaments::open_tournament(ARENA, window, cx));
    app.wait_for("the arena's Join button", |window, _| {
        window
            .try_find("tournament-join")
            .is_some_and(|join| join.disabled() != Some(true))
    });
    let joined = app.request(JoinTournament {
        system: TournamentSystem::Arena,
        id: TournamentId(ARENA.into()),
        account: Username("Tester".into()),
        password: None,
    });
    assert_eq!(joined, Reply::Done(true));
    early.stop_holding();
    app.changed_elsewhere(&[ProfileArea::Tournaments]);
    app.find("tournament-leave");
    early.release();
    app.settle();
    assert!(
        app.shows("tournament-leave"),
        "a read from before the join was shown over the one after it"
    );
}

/// Bulk pairings schedule games between the connected accounts, with each player's login and
/// the rules chosen; a paired game's clocks start with both players' logins, and its games save
/// to a database.
#[gpui_kit::test]
fn bulk_pairings_schedule_games_between_connected_accounts(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, tester) = Harness::signed_in(cx, false);
    let second = app.connect("Second", false);
    app.open("Tournaments");
    app.click("tournaments-pairings");
    app.click("bulk-new");
    app.click("bulk-rule-noAbort");
    app.click("bulk-schedule");
    app.wait_for("the pairing to reach Lichess", |_, _| {
        second.lock().writes.iter().any(|write| {
            write.starts_with("POST /api/bulk-pairing ")
                && write.contains("rules=noAbort")
                && write.contains("lip_e2e_")
        })
    });
    // Paired at once, it offers its games' clocks and saving them.
    app.find(("bulk-start-clocks", 0usize));
    let game = app.with_window(|window, _| {
        window
            .elements()
            .iter()
            .filter_map(|element| element.label())
            .find(|label| label.starts_with("Start the clocks of @"))
            .map(|label| label.to_string())
    });
    app.click_label(&game.expect("a game's Start clocks"));
    app.wait_for("both logins to start the game's clocks", |_, _| {
        [&tester, &second].iter().any(|session| {
            session.lock().writes.iter().any(|write| {
                write.starts_with("POST BulkGam0 start-clocks")
                    && write.contains("Tester")
                    && write.contains("Second")
            })
        })
    });
    app.click(("bulk-save-games", 0usize));
    let started = std::time::Instant::now();
    loop {
        let saved = app
            .request(kchess_contracts::calls::GameDbStatus {})
            .databases
            .iter()
            .any(|database| database.name.starts_with("Bulk pairing ") && database.games == 1);
        if saved {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "the bulk pairing's games were not saved"
        );
        app.settle();
    }
}

/// A pairing whose games are not yet created is cancelled once confirmed.
#[gpui_kit::test]
fn a_bulk_pairing_not_yet_paired_is_cancelled(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _) = Harness::signed_in(cx, false);
    let later = kchess_games::now_ms() as i64 + 3_600_000;
    let second = app.connect_with("Second", false, |session| {
        session.bulks.push(serde_json::json!({
            "id": "BulkLate", "games": [{ "id": "LateGam0", "white": "tester", "black": "second" }],
            "variant": "standard", "clock": { "limit": 600, "increment": 0 }, "rated": false,
            "pairAt": later, "pairedAt": null, "startClocksAt": null, "scheduledAt": later,
        }));
    });
    app.open("Tournaments");
    app.click("tournaments-pairings");
    app.click(("bulk-cancel", 0usize));
    app.click_label("Cancel pairing");
    app.wait_for("the cancel to reach Lichess", |_, _| {
        second
            .lock()
            .writes
            .iter()
            .any(|write| write == "DELETE /api/bulk-pairing/BulkLate")
    });
    app.wait_gone(("bulk-cancel", 0usize));
}
