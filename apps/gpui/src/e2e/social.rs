//! Lichess beyond playing, on the pages that show it: the puzzles failed on Lichess played
//! again, a puzzle race's results, every leaderboard's top ten, private notes about a player,
//! bookmarks added and removed, and the games the account imported. Each test reads what the
//! app asked `fake_lichess`.

use super::Harness;
use super::fake_lichess::{self, LINKED_PUZZLE, RACE, RIVAL};
use crate::pages::Page;
use crate::pages::history::HistoryPage;
use crate::pages::puzzles::Tab;
use gpui_kit::test::TestWindowExt as _;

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
fn wait_for_label(app: &mut Harness, id: impl Into<gpui_kit::ElementId>, label: &str) {
    let id = id.into();
    app.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
        window
            .try_find(id.clone())
            .is_some_and(|element| element.label() == Some(label))
    });
}

/// Signing in leaves notifications in the window's corner, which go after a while; the test's
/// clock stands still, so they are closed before a click near them.
fn clear_notifications(app: &mut Harness) {
    use gpui_kit::component::WindowExt as _;
    app.with_window(|window, cx| window.clear_notifications(cx));
}

/// The Dashboard offers to replay a theme's failed puzzles: Train then plays them, one by one,
/// and Stop goes back to training what was chosen.
#[gpui_kit::test]
fn failed_puzzles_are_replayed_from_the_dashboard(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open("Puzzles");
    super::puzzles::tab(&mut app, Tab::Stats);
    // Six played, two solved at once and one solved since: three to replay.
    wait_for_label(
        &mut app,
        ("stats-replay", 0usize),
        "Replay 3 failed puzzles",
    );
    clear_notifications(&mut app);
    app.click(("stats-replay", 0usize));
    wait_for_label(
        &mut app,
        "puzzle-replay",
        "Replaying Mate in 1 mistakes · 1 of 1",
    );
    app.wait_for("the failed puzzle on the board", |_, cx| {
        crate::shell::view::<crate::pages::puzzles::PuzzlesPage>(cx)
            .and_then(|page| page.read(cx).current_puzzle())
            .as_deref()
            == Some(LINKED_PUZZLE)
    });
    app.click("replay-stop");
    app.wait_gone("puzzle-replay");
}

/// A puzzle race's link shows its racers, best score first.
#[gpui_kit::test]
fn a_puzzle_races_results_list_its_racers(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| crate::pages::puzzles::open_race(RACE.into(), window, cx));
    wait_for_label(
        &mut app,
        ("puzzle-race-row", 0usize),
        "1. Anonymous fox, 30",
    );
    wait_for_label(&mut app, ("puzzle-race-row", 1usize), "2. Tester, 21");
    wait_for_label(&mut app, ("puzzle-race-row", 2usize), "3. Racer1, 12");
}

/// A race read while running is read again as it finishes, for its final scores: the scores of
/// the moment once stayed as its result.
#[gpui_kit::test]
fn a_running_races_results_are_read_again_at_its_finish(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| {
        crate::pages::puzzles::open_race(super::fake_lichess::RUNNING_RACE.into(), window, cx)
    });
    wait_for_label(&mut app, ("puzzle-race-row", 0usize), "1. Racer1, 1");
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(40));
    wait_for_label(&mut app, ("puzzle-race-row", 0usize), "1. Racer1, 2");
}

/// All categories shows every leaderboard's top ten; a category's name opens its whole
/// leaderboard.
#[gpui_kit::test]
fn all_categories_lists_every_top_ten(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Players");
    app.find(("players-board-row", 0usize));
    // All categories is the first choice, three above Blitz.
    app.click_label("Leaderboard speed");
    for _ in 0..3 {
        app.press("up");
    }
    app.press("enter");
    wait_for_label(&mut app, ("players-tops-category", 0usize), "Bullet");
    wait_for_label(
        &mut app,
        ("players-tops-row", 0usize),
        "1. BulletKing, 3200",
    );
    // Blitz's list follows Bullet's ten places.
    wait_for_label(
        &mut app,
        ("players-tops-row", 10usize),
        "1. BlitzQueen, 3050",
    );
    app.click(("players-tops-category", 0usize));
    app.find(("players-board-row", 0usize));
    app.wait_gone("players-tops");
}

/// A note about a player is written to Lichess and listed first.
#[gpui_kit::test]
fn a_note_about_a_player_is_saved_on_lichess(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Players");
    app.with_window(|window, cx| {
        let page = crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("Players");
        page.update(cx, |page, cx| page.show_player(RIVAL, window, cx));
    });
    app.wait_for("the notes read", |_, cx| {
        crate::shell::view::<crate::pages::players::PlayersPage>(cx)
            .is_some_and(|page| page.read(cx).notes_read())
    });
    clear_notifications(&mut app);
    app.click("players-note-add");
    app.fill_in_dialog("Note", "Plays the London every time");
    app.click("players-note-save");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/user/{RIVAL}/note"),
        &["text=Plays+the+London+every+time"],
    );
    wait_for_label(
        &mut app,
        ("players-note", 0usize),
        "Plays the London every time",
    );
}

/// An account in kid mode on Lichess keeps no notes: Players neither reads nor shows them.
#[gpui_kit::test]
fn kid_mode_hides_notes(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.connect_with("Tester", false, |session| session.kid = true);
    app.wait_for("kid mode read", |_, cx| {
        crate::accounts::handle(cx).read(cx).kid_mode(cx)
    });
    app.open("Players");
    app.with_window(|window, cx| {
        let page = crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("Players");
        page.update(cx, |page, cx| page.show_player(RIVAL, window, cx));
    });
    app.find("players-challenge");
    assert!(!app.shows("players-note-add"));
    app.with_window(|_, cx| {
        let page = crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("Players");
        assert!(!page.read(cx).notes_read());
    });
}

/// Bookmarks lists the account's bookmarked games; removing one takes it off Lichess and the
/// list.
#[gpui_kit::test]
fn a_bookmark_is_removed_from_the_list(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in_showcase(cx);
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.click(("history-source", 3usize));
    app.find(("history-bookmark", 1usize));
    clear_notifications(&mut app);
    app.click(("history-unbookmark", 0usize));
    wait_for_write(&mut app, &lichess, "POST /bookmark/", &["v=false"]);
    app.wait_gone(("history-bookmark", 1usize));
    app.find(("history-bookmark", 0usize));
}

/// Another account made active reads its own bookmarks: the first account's stayed listed,
/// and removing one there removed the new account's.
#[gpui_kit::test]
fn bookmarks_follow_the_active_account(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in_showcase(cx);
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.click(("history-source", 3usize));
    app.find(("history-bookmark", 1usize));
    let second = app.connect_with("Second", false, |session| {
        session.bookmarks = Some(Vec::new())
    });
    let name = second.lock().username.clone();
    app.cx
        .update(|cx| crate::online::set_active_account(&name, cx));
    app.wait_gone(("history-bookmark", 0usize));
}

/// An open Lichess game says whether it is bookmarked, and Bookmark turns it on and off.
#[gpui_kit::test]
fn an_open_lichess_game_is_bookmarked_and_unbookmarked(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in_showcase(cx);
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.click(("history-source", 2usize));
    app.wait_for("the synced games", |_, cx| {
        crate::shell::view::<HistoryPage>(cx)
            .is_some_and(|page| page.read(cx).first_lichess().is_some())
    });
    app.with_window(|window, cx| {
        let page = crate::shell::view::<HistoryPage>(cx).expect("the history page");
        page.update(cx, |page, cx| page.open_first_lichess(window, cx));
    });
    // The newest game is among the bookmarks.
    wait_for_label(&mut app, "lichess-bookmark", "Bookmarked");
    clear_notifications(&mut app);
    app.click("lichess-bookmark");
    wait_for_write(&mut app, &lichess, "POST /bookmark/", &["v=false"]);
    wait_for_label(&mut app, "lichess-bookmark", "Bookmark");
    app.click("lichess-bookmark");
    wait_for_write(&mut app, &lichess, "POST /bookmark/", &["v=true"]);
    wait_for_label(&mut app, "lichess-bookmark", "Bookmarked");
}

/// Imported lists the games the account imported to Lichess; one opens on the analysis board.
#[gpui_kit::test]
fn imported_games_open_on_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.click(("history-source", 4usize));
    wait_for_label(&mut app, ("history-imported", 0usize), "Ann – Bo");
    clear_notifications(&mut app);
    app.click(("history-imported", 0usize));
    app.wait_for_page(Page::Analysis);
}
