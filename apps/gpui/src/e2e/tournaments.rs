//! A Lichess tournament in the whole app, over the real core and the stand-in Lichess: what
//! joining, downloading an event's games, the organiser's tools (Edit, Teams, Next round, Cancel
//! event), a Swiss event's TRF and bulk pairings send to Lichess, a join made in another window,
//! and a player's tournaments on Players. The page's own behaviour (the schedule, an event's
//! standings, results and teams, its forms, and its failures) is tested in its crate,
//! `kchess-page-tournaments`, over a scripted core.

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

use super::Harness;
use super::fake_lichess::{self, ARENA, BATTLE, DONE_ARENA, ORGANISER, SWISS};

/// Opens the event `id` of `system` and waits for its details.
fn open_event(app: &mut Harness, system: &'static str, id: &str) {
    let id = id.to_string();
    app.with_window(move |window, cx| {
        crate::pages::tournaments::open_event(system, &id, window, cx)
    });
}

/// Waits until a write starting with `start` and holding each of `parts` reached Lichess.
fn wait_for_write(app: &mut Harness, lichess: &fake_lichess::Handle, start: &str, parts: &[&str]) {
    app.wait_for(&format!("{start} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(start) && parts.iter().all(|part| write.contains(part)))
    });
}

/// Waits until the element `id` reads `label`.
fn wait_for_label(app: &mut Harness, id: (&'static str, usize), label: &str) {
    app.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
        window
            .try_find(id)
            .is_some_and(|element| element.label() == Some(label))
    });
}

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
        team: None,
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

/// A team battle is joined with the team chosen of the account's battle teams: Lichess refuses a
/// join without one ("Missing team"), and KChess sent none before 2026-12-03.
#[gpui_kit::test]
fn a_team_battle_is_joined_with_the_chosen_team(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_event(&mut app, "arena", BATTLE);
    wait_for_label(&mut app, ("tournament-battle-team", 1), "Rivals");
    app.click(("tournament-battle-team", 1usize));
    app.click("tournament-join");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/tournament/{BATTLE}/join"),
        &["team=kc-rivals"],
    );
}

/// Download games puts a finished arena's games into a new database named after it.
#[gpui_kit::test]
fn download_games_makes_a_database_of_the_events_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.online();
    open_event(&mut app, "arena", DONE_ARENA);
    app.click("tournament-download");
    app.click("target-confirm");
    app.wait_for("the event's games in a database", |_, cx| {
        cx.global::<crate::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.name == "Finished Club Arena" && database.games == 2)
    });
}

/// The account's own arena offers Edit, which opens its settings filled in and saves them to
/// Lichess; someone else's offers none of the organiser's tools.
#[gpui_kit::test]
fn edit_saves_the_accounts_own_arena(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_event(&mut app, "arena", ARENA);
    app.find("tournament-join");
    assert!(!app.shows("tournament-edit"));
    open_event(&mut app, "arena", BATTLE);
    app.click("tournament-edit");
    app.fill_in_dialog("Name", "Renamed Club");
    app.click("arena-create");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/tournament/{BATTLE} "),
        &["name=Renamed+Club", "clockTime=10"],
    );
}

/// Cancel event asks first, then ends the account's own arena on Lichess.
#[gpui_kit::test]
fn cancel_event_ends_the_accounts_own_arena_once_confirmed(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_event(&mut app, "arena", BATTLE);
    app.click("tournament-end");
    app.find("ok");
    assert!(
        lichess.lock().writes.is_empty(),
        "ended before it was confirmed"
    );
    app.click("ok");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/tournament/{BATTLE}/terminate"),
        &[],
    );
}

/// Teams sets the teams of the account's team battle, one more added, and how many leaders count.
#[gpui_kit::test]
fn teams_saves_a_team_battles_teams(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_event(&mut app, "arena", BATTLE);
    app.click("tournament-teams");
    app.fill_in_dialog("Team ids", "kc-club, kc-rivals, kc-third");
    app.click(("team-battle", 2usize));
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/tournament/team-battle/{BATTLE}"),
        &["teams=kc-club%2Ckc-rivals%2Ckc-third", "nbLeaders=5"],
    );
}

/// The account's own Swiss event can be edited and its next round started at a time.
#[gpui_kit::test]
fn edit_and_next_round_save_the_accounts_own_swiss(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_event(&mut app, "swiss", SWISS);
    app.click("tournament-edit");
    app.click(("swiss", 2usize));
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/swiss/{SWISS}/edit"),
        &["clock.limit=600", "clock.increment=5", "nbRounds=7"],
    );
    app.wait_gone(("swiss", 2usize));
    app.click("tournament-next-round");
    app.click(("next-round", 2usize));
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/swiss/{SWISS}/schedule-next-round"),
        &["date="],
    );
}

/// Save TRF writes a Swiss event's report file where the person picks.
#[gpui_kit::test]
fn save_trf_writes_the_swiss_report_file(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.online();
    open_event(&mut app, "swiss", SWISS);
    app.click("tournament-trf");
    app.wait_for_save_dialog();
    let folder = tempfile::tempdir().expect("a folder to save in");
    let path = folder.path().join("club.trf");
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    app.wait_for("the report file", |_, _| {
        std::fs::read_to_string(&path).is_ok_and(|text| text == fake_lichess::SWISS_TRF)
    });
}

/// A player's profile lists the arenas they played, with their rank and score, and those they
/// organised; each opens the event.
#[gpui_kit::test]
fn a_players_profile_lists_their_tournaments(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.online();
    app.with_window(|window, cx| crate::pages::players::open_player(ORGANISER, window, cx));
    app.wait_for("the arena they played", |window, _| {
        window
            .try_find(("players-played", 0usize))
            .is_some_and(|row| {
                row.label()
                    .is_some_and(|label| label.starts_with("Played Arena"))
            })
    });
    app.click(("players-events-tab", 1usize));
    app.wait_for("the arena they organised", |window, _| {
        window
            .try_find(("players-organised", 0usize))
            .is_some_and(|row| {
                row.label()
                    .is_some_and(|label| label.starts_with("Organised Arena"))
            })
    });
    app.click(("players-organised", 0usize));
    app.wait_for_page(crate::pages::Page::Tournaments);
    app.find("tournament-download");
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
                write.starts_with("POST kcBulkG0 start-clocks")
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
    let later = kchess_games::now_ms() + 3_600_000;
    let second = app.connect_with("Second", false, |session| {
        session.bulks.push(serde_json::json!({
            "id": "BulkLate", "games": [{ "id": "kcLateG0", "white": "tester", "black": "second" }],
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
