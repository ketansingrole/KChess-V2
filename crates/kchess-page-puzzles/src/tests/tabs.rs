//! The Daily, History and Lichess stats tabs: the puzzle of the day and a linked puzzle, every
//! attempt with its filters and actions, and the account's numbers from Lichess.

use kchess_contracts::calls;
use kchess_contracts::types::{
    PuzzleActivityEntry, PuzzleAttempt, PuzzleDashboard, PuzzleProgress, PuzzleTrainMode, Reply,
};
use kchess_ui_nav::page::{PageTab as _, PageView as _};
use serde_json::json;

use super::train::deal;
use super::{Board, Page, Tab, args, data, mate_in_one, open};
use crate::{Action, PuzzlesPage};

/// An attempt logged here: `outcome` in `mode`, of the puzzle `id`, `at` ms after the epoch.
fn attempt(id: &str, mode: &str, outcome: &str, at: i64) -> PuzzleAttempt {
    serde_json::from_value(json!({
        "id": at, "at": at, "day": "2026-12-01", "puzzle": mate_in_one(id), "mode": mode,
        "retry": false, "outcome": outcome, "hinted": false, "found": 1, "total": 1,
        "wrong": u32::from(outcome != "solved"),
    }))
    .expect("an attempt")
}

impl Page {
    fn tab(&mut self) -> Tab {
        self.read_with(|_, cx| Tab::stored(cx))
    }

    fn choose(&mut self, tab: Tab) {
        self.in_window(|_, cx| tab.store(cx));
    }
}

/// The puzzle of the day is played on its own board, with no Next; Hint and Flip work on it.
#[gpui_kit::test]
fn the_daily_puzzle_is_played_on_its_board(cx: &mut gpui_kit::TestAppContext) {
    let day = crate::daily::utc_day();
    let mut page = open(cx, Tab::Daily, |core| {
        core.answer::<calls::PuzzleDaily>(mate_in_one("Daily1"));
        deal(core, vec![mate_in_one("Puz01")]);
    });
    assert!(page.shows("daily-panel"));
    assert!(page.shows_label("Find the best move for White"));
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert_eq!(
        actions,
        [
            Action::Hint,
            Action::Solution,
            Action::Flip,
            Action::CopyFen
        ]
    );
    page.on_page(|page, _, cx| page.act(Action::Hint, cx));
    page.play("h5f7");
    assert!(page.shows_label("Puzzle solved"));
    assert!(!page.shows("puzzle-next"));
    // Nothing of the day's puzzle is logged: it is not training.
    assert!(page.logged().is_empty());
    // Shown again the same day, it is not fetched again. Across the UTC day's end the next
    // day's puzzle is rightly fetched, so the count is only certain when the day is unchanged.
    page.show();
    if crate::daily::utc_day() == day {
        assert_eq!(page.script.count::<calls::PuzzleDaily>(), 1);
    }
}

/// The daily puzzle cannot be fetched: Try again, or the downloaded puzzles on Train.
#[gpui_kit::test]
fn a_daily_puzzle_that_cannot_be_fetched_offers_the_downloaded_ones(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Tab::Daily, |core| {
        core.fail::<calls::PuzzleDaily>("Lichess is unreachable");
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::LocalPuzzles>(vec![mate_in_one("Local01")]);
    });
    assert!(page.shows("daily-retry"));
    assert!(!page.shows("chess-board"));
    page.click("daily-retry");
    assert_eq!(page.script.count::<calls::PuzzleDaily>(), 2);
    // Shown again, the failure stays for Try again rather than asking again by itself.
    page.show();
    assert_eq!(page.script.count::<calls::PuzzleDaily>(), 2);
    page.click("daily-downloaded");
    assert_eq!(page.tab(), Tab::Train);
    assert_eq!(
        page.read_with(|_, cx| PuzzlesPage::mode(cx)),
        PuzzleTrainMode::Offline
    );
    assert_eq!(page.on_board().as_deref(), Some("Local01"));
}

/// A linked puzzle shows on Daily until Today's puzzle; one still on its way when Today's
/// puzzle is pressed does not replace it.
#[gpui_kit::test]
fn a_linked_puzzle_gives_way_to_todays(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::PuzzleDaily>(mate_in_one("Daily1"))
            .on::<calls::PuzzleById>(|call| Ok(mate_in_one(&call.id.0)));
    });
    page.in_window(|window, cx| crate::open_puzzle("Linked1".into(), window, cx));
    assert_eq!(page.tab(), Tab::Daily);
    let daily = page.read(|page| page.daily.clone().expect("Daily"));
    let shown = |page: &mut Page| {
        page.read_with(|_, cx| {
            let board = daily.read(cx).shown_board()?;
            Some(board.read(cx).puzzle()?.puzzle.id.clone())
        })
    };
    assert_eq!(shown(&mut page).as_deref(), Some("Linked1"));
    page.click("daily-today");
    assert_eq!(shown(&mut page).as_deref(), Some("Daily1"));
    assert!(!page.shows("daily-today"));

    let hold = page.script.hold::<calls::PuzzleById>();
    page.in_window(|window, cx| crate::open_puzzle("Linked2".into(), window, cx));
    page.click("daily-today");
    hold.release();
    page.settle();
    assert_eq!(shown(&mut page).as_deref(), Some("Daily1"));

    // A link that cannot be fetched is tried again by its id.
    page.script.fail::<calls::PuzzleById>("No such puzzle");
    page.in_window(|window, cx| crate::open_puzzle("Gone1".into(), window, cx));
    let asked = page.script.count::<calls::PuzzleById>();
    page.click("daily-retry");
    assert_eq!(page.script.count::<calls::PuzzleById>(), asked + 1);
    assert_eq!(
        args::<calls::PuzzleById>(&page).last(),
        Some(&json!("Gone1"))
    );
}

/// History lists every attempt, newest first; the unsolved filter and the mode filter narrow
/// it, and a row is tried again on Train or opened on the analysis board.
#[gpui_kit::test]
fn history_lists_the_attempts_to_try_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::PuzzleProgress>(PuzzleProgress {
            recent: vec![
                attempt("Hist02", "offline", "missed", 2_000_000),
                attempt("Hist01", "practice", "solved", 1_000_000),
            ],
            ..PuzzleProgress::default()
        });
    });
    let opened = Board::set(&mut page);
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert!(page.shows(("puzzle-retry", 1usize)));
    assert!(!page.shows("puzzle-history-refresh"));
    page.click(("puzzle-history-result", 1usize));
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert!(!page.shows(("puzzle-retry", 1usize)));
    page.click(("puzzle-history-result", 0usize));
    page.click_label("Puzzle mode");
    page.press("down");
    page.press("enter");
    let filter = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_history_filter.clone());
    assert_eq!(filter.as_deref(), Some("practice"));
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert!(!page.shows(("puzzle-retry", 1usize)));

    page.click(("puzzle-analyse", 0usize));
    assert_eq!(*opened.borrow(), ["puzzle Hist01 0"]);
    page.click(("puzzle-retry", 0usize));
    assert_eq!(page.tab(), Tab::Train);
    assert_eq!(page.on_board().as_deref(), Some("Hist01"));
    assert!(page.read(|page| page.session.state().is_retry));
}

/// No puzzles played: Train leads back to training.
#[gpui_kit::test]
fn an_empty_history_leads_to_training(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
    });
    page.click("puzzle-history-train");
    assert_eq!(page.tab(), Tab::Train);
}

/// With an account, History adds what Lichess recorded; Refresh reads it again, and a login
/// without the permission is offered Reconnect.
#[gpui_kit::test]
fn history_adds_what_lichess_recorded(cx: &mut gpui_kit::TestAppContext) {
    let entry: PuzzleActivityEntry = serde_json::from_value(json!({
        "date": 5_000_000, "win": false, "puzzle": mate_in_one("Lich01"),
    }))
    .expect("an entry");
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::LoadData>(data(&["alice"]))
            .answer::<calls::PuzzleActivity>(Reply::Done(vec![entry]));
    });
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert_eq!(
        args::<calls::PuzzleActivity>(&page)[0],
        json!("alice"),
        "the account's activity"
    );
    page.script
        .answer::<calls::PuzzleActivity>(Reply::NeedsReconnect);
    page.click("puzzle-history-refresh");
    assert_eq!(page.script.count::<calls::PuzzleActivity>(), 2);
    assert!(page.shows("puzzle-history-reconnect"));
}

/// Without an account the stats ask for one.
#[gpui_kit::test]
fn stats_ask_for_an_account(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Stats, |_| {});
    assert!(page.shows("stats-connect"));
    assert!(!page.shows("stats-refresh"));
}

/// The account's numbers from Lichess: rating, puzzles played, first-try share and
/// performance, the rating history, and the themes to train or replay.
#[gpui_kit::test]
fn stats_show_the_accounts_numbers_and_lead_to_training(cx: &mut gpui_kit::TestAppContext) {
    let dashboard: PuzzleDashboard = serde_json::from_value(json!({
        "global": { "nb": 40, "firstWins": 30, "replayWins": 2, "performance": 1700 },
        "themes": {
            "fork": { "results": { "nb": 10, "firstWins": 5, "replayWins": 1, "performance": 1500 } },
            "pin": { "results": { "nb": 8, "firstWins": 8, "replayWins": 0, "performance": 1900 } },
            "skewer": { "results": { "nb": 1, "firstWins": 0, "performance": 1200 } },
        },
    }))
    .expect("a dashboard");
    let mut page = open(cx, Tab::Stats, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::LoadData>(data(&["alice"]))
            .answer::<calls::Profile>(
                serde_json::from_value(json!({
                    "username": "alice",
                    "perfs": { "puzzle": { "games": 1234, "rating": 1650, "prog": 12 } },
                }))
                .expect("a profile"),
            )
            .answer::<calls::RatingHistory>(
                serde_json::from_value(json!([
                    { "name": "Puzzles", "points": [[2026, 0, 1, 1500], [2026, 5, 1, 1650]] },
                ]))
                .expect("a history"),
            )
            .answer::<calls::PuzzleDashboard>(Reply::Done(dashboard))
            .answer::<calls::StormDashboard>(
                serde_json::from_value(json!({
                    "high": { "day": 12, "week": 20, "allTime": 31 },
                    "days": [{ "_id": "2026/12/1", "runs": 3, "score": 20, "moves": 45,
                               "errors": 5, "combo": 18 }],
                }))
                .expect("Storm results"),
            )
            .answer::<calls::PuzzleReplay>(Reply::NeedsReconnect);
    });
    assert!(page.shows("puzzle-stats"));
    assert_eq!(
        args::<calls::PuzzleDashboard>(&page)[0],
        json!("alice"),
        "the account's dashboard"
    );
    // Weakest first, and a theme tried once is left out.
    assert_eq!(
        page.label(("stats-replay", 0usize)).as_deref(),
        Some("Replay 4 failed puzzles")
    );
    assert!(page.shows(("stats-train", 1usize)));
    assert!(!page.shows(("stats-train", 2usize)));
    assert!(page.shows("puzzle-rating-area"));
    page.click_label("Period");
    page.press("up");
    page.press("enter");
    assert_eq!(
        page.read_with(|_, cx| crate::prefs::get(cx).puzzle_dashboard_days),
        Some(7)
    );
    assert_eq!(page.script.count::<calls::PuzzleDashboard>(), 2);
    page.click("stats-refresh");
    assert_eq!(page.script.count::<calls::PuzzleDashboard>(), 3);

    page.click(("stats-train", 0usize));
    assert_eq!(page.tab(), Tab::Train);
    let angle = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_angle.clone());
    assert_eq!(angle.as_deref(), Some("fork"));

    // Storm · Streak · Rush shows the account's Storm results beside its menu.
    page.choose(Tab::Rush);
    assert!(page.shows("puzzle-rush"));
    assert!(!page.shows("storm-connect"));

    page.choose(Tab::Stats);
    page.click(("stats-replay", 0usize));
    assert_eq!(page.tab(), Tab::Train);
    assert_eq!(page.phase(), crate::Phase::Reconnect);
}

/// Lichess wants the account reconnected for its dashboard: the stats say so.
#[gpui_kit::test]
fn stats_without_the_permission_offer_reconnect(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Stats, |core| {
        core.answer::<calls::LoadData>(data(&["alice", "bob"]))
            .fail::<calls::Profile>("Lichess is unreachable")
            .fail::<calls::RatingHistory>("Lichess is unreachable")
            .fail::<calls::StormDashboard>("Lichess is unreachable")
            .answer::<calls::PuzzleDashboard>(Reply::NeedsReconnect);
        deal(core, vec![mate_in_one("Puz01")]);
    });
    assert!(page.shows("stats-reconnect"));
    // Another account's numbers.
    page.click_label("Account");
    page.press("down");
    page.press("enter");
    assert_eq!(
        args::<calls::PuzzleDashboard>(&page).last(),
        Some(&json!("bob"))
    );
    let account = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_account.clone());
    assert_eq!(account.as_deref(), Some("bob"));
}

/// A Lichess puzzle race's results open over Puzzles: the racers, best first, read again as a
/// race still running finishes; one that cannot be read offers Try again.
#[gpui_kit::test]
fn a_races_results_are_shown(cx: &mut gpui_kit::TestAppContext) {
    let finishes_at = kchess_host::now_ms() + 60_000;
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.fail::<calls::PuzzleRace>("Lichess is unreachable");
    });
    page.in_window(|window, cx| crate::open_race("Race1".into(), window, cx));
    assert!(page.shows("puzzle-race-retry"));
    page.script.answer::<calls::PuzzleRace>(
        serde_json::from_value(json!({
            "id": "Race1", "owner": "alice", "puzzles": 40, "startsAt": 0,
            "finishesAt": finishes_at,
            "players": [
                { "name": "alice", "score": 30, "user": true },
                { "name": "Anonymous Pawn", "score": 12, "user": false },
            ],
        }))
        .expect("a race"),
    );
    page.click("puzzle-race-retry");
    assert_eq!(
        page.label(("puzzle-race-row", 0usize)).as_deref(),
        Some("1. alice, 30")
    );
    assert_eq!(
        page.label(("puzzle-race-row", 1usize)).as_deref(),
        Some("2. Anonymous Pawn, 12")
    );
    assert!(page.shows("puzzle-race-refresh"));
    page.click("puzzle-race-refresh");
    assert_eq!(page.script.count::<calls::PuzzleRace>(), 3);
    // Once it has finished, its final scores are read.
    page.wait(std::time::Duration::from_secs(62));
    assert_eq!(page.script.count::<calls::PuzzleRace>(), 4);
}
