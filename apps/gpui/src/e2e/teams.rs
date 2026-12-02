//! The Teams page: Lichess's teams found and opened, with their members, events and messages;
//! joining and leaving one; and a leader's tools (requests to join, removing a member, a message
//! to every member). Each test reads what the app asked `fake_lichess`.

use super::Harness;
use super::fake_lichess::{self, HOPEFUL, OPEN_TEAM, QUIET_TEAM, TEAM};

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
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
        window
            .try_find(id)
            .is_some_and(|element| element.label() == Some(label))
    });
}

/// Scroll the page, down and then back up, until `id` is in view: a team's lists run past the
/// window's height.
fn reveal(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::test::TestWindowExt as _;
    let id = id.into();
    // Drawn first, wherever it lies: the team's lists arrive after the page opens.
    let drawn = id.clone();
    app.wait_for(&format!("{drawn:?} drawn"), |window, _| {
        window.try_find(drawn.clone()).is_some()
    });
    for step in (0..30).map(|_| -300.).chain((0..60).map(|_| 300.)) {
        if app.shows(id.clone()) {
            return;
        }
        app.with_window(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(step));
            window.scroll("teams-page", gpui_kit::ScrollDelta::Pixels(by), cx);
        });
    }
    app.find(id);
}

/// Scroll `id` into view and click it. Notifications in the window's corner cover a row's
/// buttons and go only after a while, which the test's clock never reaches, so they are closed
/// once `id` is in place, just before the click. Closed before scrolling, one that came after
/// took the click meant for a member's Remove on Windows (2026-12-01).
fn click(app: &mut Harness, id: impl Into<gpui_kit::ElementId>) {
    use gpui_kit::component::WindowExt as _;
    let id = id.into();
    reveal(app, id.clone());
    app.with_window(|window, cx| window.clear_notifications(cx));
    app.cx.run_until_parked();
    app.click(id);
}

fn open_team(app: &mut Harness, id: &str) {
    let id = id.to_string();
    app.with_window(move |window, cx| crate::pages::teams::open_team(&id, window, cx));
}

/// The page lists Lichess's most popular teams, a page at a time.
#[gpui_kit::test]
fn the_most_popular_teams_are_listed_a_page_at_a_time(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Teams");
    wait_for_label(&mut app, ("teams-found", 0), "KChess Club, 25 members");
    click(&mut app, "teams-found-page-2");
    wait_for_label(&mut app, ("teams-found", 0), "Quiet Bishops, 2 members");
}

/// A search lists the teams it finds.
#[gpui_kit::test]
fn a_search_finds_teams_by_name(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Teams");
    app.fill_in_dialog("Search teams", "quiet");
    app.press("enter");
    wait_for_label(&mut app, ("teams-found", 0), "Quiet Bishops, 2 members");
    assert!(!app.shows(("teams-found", 1usize)));
}

/// A team opens with its members, the newest first, and its arenas.
#[gpui_kit::test]
fn a_team_shows_its_members_and_events(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Teams");
    open_team(&mut app, TEAM);
    reveal(&mut app, ("teams-member", 0usize));
    reveal(&mut app, ("teams-event", 0usize));
}

/// Join puts the account in a team anyone may join at once.
#[gpui_kit::test]
fn join_enters_an_open_team(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Teams");
    open_team(&mut app, OPEN_TEAM);
    click(&mut app, "teams-join");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /team/{OPEN_TEAM}/join"),
        &[],
    );
    reveal(&mut app, "teams-leave");
}

/// A team whose leaders review who joins asks for a message, sends it with the request, and
/// shows the request as sent.
#[gpui_kit::test]
fn joining_a_reviewed_team_sends_a_message(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Teams");
    open_team(&mut app, QUIET_TEAM);
    click(&mut app, "teams-join");
    app.fill_in_dialog(
        "Message to the leaders",
        "I play in the club every Thursday night",
    );
    app.click("team-join-send");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /team/{QUIET_TEAM}/join"),
        &["message=I+play+in+the+club+every+Thursday+night"],
    );
    reveal(&mut app, "teams-requested");
}

/// Leave asks first, then takes the account out of the team.
#[gpui_kit::test]
fn leave_asks_then_leaves(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    lichess.lock().teams = true;
    app.open("Teams");
    open_team(&mut app, TEAM);
    click(&mut app, "teams-leave");
    app.find("ok");
    let quit = format!("POST /team/{TEAM}/quit");
    assert!(lichess.lock().writes.iter().all(|w| !w.starts_with(&quit)));
    app.click("ok");
    wait_for_write(&mut app, &lichess, &quit, &[]);
}

/// A leader sees who asked to join and accepts them.
#[gpui_kit::test]
fn a_leader_accepts_a_request_to_join(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    lichess.lock().teams = true;
    app.open("Teams");
    open_team(&mut app, TEAM);
    click(&mut app, ("teams-accept", 0usize));
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/team/{TEAM}/request/{HOPEFUL}/accept"),
        &[],
    );
}

/// A leader declines a request to join.
#[gpui_kit::test]
fn a_leader_declines_a_request_to_join(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    lichess.lock().teams = true;
    app.open("Teams");
    open_team(&mut app, TEAM);
    click(&mut app, ("teams-decline", 0usize));
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/team/{TEAM}/request/{HOPEFUL}/decline"),
        &[],
    );
}

/// A leader removes a member once they confirm.
#[gpui_kit::test]
fn a_leader_removes_a_member_once_confirmed(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    lichess.lock().teams = true;
    app.open("Teams");
    open_team(&mut app, TEAM);
    click(&mut app, ("teams-kick", 0usize));
    app.find("ok");
    let kick = format!("POST /api/team/{TEAM}/kick/Member01");
    assert!(lichess.lock().writes.iter().all(|w| !w.starts_with(&kick)));
    app.click("ok");
    wait_for_write(&mut app, &lichess, &kick, &[]);
}

/// A leader writes to every member of the team at once.
#[gpui_kit::test]
fn a_leader_messages_every_member(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    lichess.lock().teams = true;
    app.open("Teams");
    open_team(&mut app, TEAM);
    click(&mut app, "teams-message");
    app.fill_in_dialog("Message", "Club Swiss tonight");
    app.click("team-message-send");
    // Every member gets it: asked first.
    app.click("ok");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /team/{TEAM}/pm-all"),
        &["message=Club+Swiss+tonight"],
    );
}

/// The page lists the account's teams and their leaders' messages.
#[gpui_kit::test]
fn the_accounts_teams_and_their_messages_are_listed(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    lichess.lock().teams = true;
    app.open("Teams");
    wait_for_label(&mut app, ("teams-mine", 0), "KChess Club, 25 members");
    reveal(&mut app, ("teams-update", 0usize));
}
