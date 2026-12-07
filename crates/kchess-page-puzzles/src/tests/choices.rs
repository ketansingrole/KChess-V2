//! What the Train tab trains: the theme, difficulty, side and account chosen, an opening's
//! puzzles, missed puzzles to review, an earlier puzzle tried again, the mistakes failed on
//! Lichess replayed, the session's tally and a puzzle left unfinished at quit.

use kchess_contracts::calls;
use kchess_contracts::types::{
    PuzzleAttempt, PuzzleColor, PuzzleDifficulty, PuzzleProgress, PuzzleReplay, PuzzleSolveResult,
    PuzzleTrainMode, Reply,
};
use serde_json::json;

use super::train::deal;
use super::{Page, Tab, args, data, drawn, mate_in_one, open, puzzle};
use crate::{Phase, PuzzlesPage};

fn practice(cx: &mut gpui_kit::TestAppContext) -> Page {
    open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01"), mate_in_one("Puz02")]);
    })
}

/// An attempt logged earlier: `outcome`, of the puzzle `id`.
fn attempt(id: &str, outcome: &str) -> PuzzleAttempt {
    serde_json::from_value(json!({
        "id": 1, "at": 0, "day": "2026-12-01", "puzzle": mate_in_one(id), "mode": "practice",
        "retry": false, "outcome": outcome, "hinted": false, "found": 0, "total": 1, "wrong": 1,
        "wrongMoves": [{ "index": 0, "uci": "h5h7" }],
    }))
    .expect("an attempt")
}

/// The theme, difficulty and side chosen in the panel's selects are kept, and the next puzzle
/// follows them.
#[gpui_kit::test]
fn the_choices_are_kept_and_the_next_puzzle_follows_them(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    page.click_label("Difficulty");
    page.press("down");
    page.press("enter");
    let chosen = page.read_with(|_, cx| crate::difficulty(cx));
    assert_eq!(chosen, PuzzleDifficulty::Harder);
    assert_eq!(
        args::<calls::PuzzleNext>(&page).last(),
        Some(&json!({ "account": "", "angle": "mix", "difficulty": "harder" }))
    );
    page.click_label("Play as");
    page.press("down");
    page.press("enter");
    assert_eq!(page.read_with(|_, cx| crate::color(cx)), PuzzleColor::White);
    assert_eq!(
        args::<calls::PuzzleNext>(&page).last(),
        Some(&json!({ "account": "", "angle": "mix", "difficulty": "harder", "color": "white" }))
    );
    page.on_page(|page, window, cx| page.choose_difficulty(PuzzleDifficulty::Easiest, window, cx));
    assert_eq!(
        page.read_with(|_, cx| crate::difficulty(cx)),
        PuzzleDifficulty::Easiest
    );
    // The theme pill of a finished puzzle trains its theme.
    page.play("h5f7");
    page.click_label("Train Mate in 1");
    let angle = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_angle.clone());
    assert_eq!(angle.as_deref(), Some("mateIn1"));
    assert_eq!(
        args::<calls::PuzzleNext>(&page)
            .last()
            .map(|draw| draw["angle"].clone()),
        Some(json!("mateIn1"))
    );
    // A page made afresh starts from what was chosen.
    page.reopen(Some(super::size()), PuzzlesPage::new);
    page.show();
    assert_eq!(
        args::<calls::PuzzleNext>(&page).last(),
        Some(
            &json!({ "account": "", "angle": "mateIn1", "difficulty": "easiest", "color": "white" })
        )
    );
}

/// Openings' Puzzles trains the opening's puzzles, offered among the themes.
#[gpui_kit::test]
fn an_openings_puzzles_are_trained(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    page.in_window(|window, cx| {
        let link = kchess_ui_nav::link::Link::OpeningPuzzles("Sicilian Defense".into());
        kchess_ui_nav::link::follow(link, window, cx);
    });
    let key = kchess_domain::training::openings::opening_key("Sicilian Defense");
    assert_eq!(
        args::<calls::PuzzleNext>(&page)
            .last()
            .map(|draw| draw["angle"].clone()),
        Some(json!(key))
    );
    let listed = page.read(|page| page.theme_list.iter().any(|theme| theme.key == key));
    assert!(listed, "the opening is among the themes");
}

/// Home's missed puzzles are played first, unrated, one after another; then training goes on.
#[gpui_kit::test]
fn missed_puzzles_from_home_come_first(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    let drawn_before = page.script.count::<calls::PuzzleNext>();
    page.in_window(|window, cx| {
        let puzzles = vec![mate_in_one("Miss01"), mate_in_one("Miss02")];
        kchess_ui_nav::link::follow(
            kchess_ui_nav::link::Link::ReviewPuzzles(puzzles),
            window,
            cx,
        )
    });
    assert_eq!(page.on_board().as_deref(), Some("Miss01"));
    assert!(page.read(|page| page.session.state().is_retry && page.reviewing));
    assert_eq!(
        page.read_with(|page, cx| page.source_text(PuzzleTrainMode::Practice, cx)),
        Some("Missed puzzle · 1 more".to_string())
    );
    page.play("h5f7");
    page.click("puzzle-next");
    assert_eq!(page.on_board().as_deref(), Some("Miss02"));
    assert_eq!(
        page.read_with(|page, cx| page.source_text(PuzzleTrainMode::Practice, cx)),
        Some("Missed puzzle · unrated".to_string())
    );
    page.click("puzzle-next");
    assert_eq!(page.script.count::<calls::PuzzleNext>(), drawn_before + 1);
    assert_eq!(page.on_board().as_deref(), Some("Puz02"));
    // Retries are logged as retries, and not counted in the session.
    let logged = page.logged();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0]["retry"], true);
    assert_eq!(page.read(|page| page.session.state().session.solved), 0.);
}

/// The latest attempts sit under the puzzle: one is tried again from its menu, unrated.
#[gpui_kit::test]
fn a_recent_attempt_is_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        let progress = PuzzleProgress {
            recent: vec![attempt("Old01", "missed")],
            day_streak: 3,
            ..PuzzleProgress::default()
        };
        core.answer::<calls::PuzzleProgress>(progress);
    });
    let label = "Missed, 0/1 moves · 1 wrong, rated 1500";
    assert!(page.shows_label(label));
    page.click(("attempt", 0usize));
    page.click_label("Try again");
    assert_eq!(page.on_board().as_deref(), Some("Old01"));
    assert_eq!(
        page.read_with(|page, cx| page.source_text(PuzzleTrainMode::Practice, cx)),
        Some("Retry · unrated".to_string())
    );
    // A retry sends nothing to Lichess, even with an account.
    page.play("h5f7");
    assert_eq!(page.script.count::<calls::PuzzleSolve>(), 0);
}

/// Reset starts the session's tally again.
#[gpui_kit::test]
fn reset_starts_the_tally_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = practice(cx);
    page.play("h5f7");
    page.click("puzzle-next");
    assert_eq!(page.read(|page| page.session.state().session.solved), 1.);
    page.click("puzzle-reset");
    assert_eq!(page.read(|page| page.session.state().session.solved), 0.);
}

/// With two accounts connected, rated puzzles go to the one chosen.
#[gpui_kit::test]
fn rated_puzzles_go_to_the_account_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        core.answer::<calls::LoadData>(data(&["alice", "bob"]))
            .answer::<calls::PuzzleNext>(drawn(mate_in_one("Puz01")));
    });
    page.click(("puzzle-mode", 2usize));
    assert_eq!(
        args::<calls::PuzzleNext>(&page)
            .last()
            .map(|draw| draw["account"].clone()),
        Some(json!("alice"))
    );
    page.click_label("Account");
    page.press("down");
    page.press("enter");
    assert_eq!(
        args::<calls::PuzzleNext>(&page)
            .last()
            .map(|draw| draw["account"].clone()),
        Some(json!("bob"))
    );
    assert_eq!(
        page.read_with(|page, cx| page.source_text(PuzzleTrainMode::Rated, cx)),
        Some("Rated · @bob".to_string())
    );
}

/// Replaying the puzzles of a theme failed on Lichess: listed, played one by one, then the way
/// back to training.
#[gpui_kit::test]
fn mistakes_failed_on_lichess_are_replayed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        core.answer::<calls::LoadData>(data(&["alice"]))
            .answer::<calls::PuzzleNext>(drawn(mate_in_one("Puz01")))
            .answer::<calls::PuzzleSolve>(Reply::Done(PuzzleSolveResult { rating_diff: None }))
            .answer::<calls::PuzzleReplay>(Reply::Done(PuzzleReplay {
                days: 30,
                theme: "fork".into(),
                name: "Fork".into(),
                remaining: vec!["Fork01".into(), "Fork02".into()],
            }))
            .on::<calls::PuzzleById>(|call| Ok(mate_in_one(&call.id.0)));
    });
    page.on_page(|page, _, cx| page.replay_mistakes(30, "fork", cx));
    assert_eq!(page.on_board().as_deref(), Some("Fork01"));
    assert_eq!(
        page.label("puzzle-replay").as_deref(),
        Some("Replaying Fork mistakes · 1 of 2")
    );
    page.play("h5f7");
    // A replayed puzzle is practice: sent to Lichess unrated, for its theme.
    assert_eq!(
        args::<calls::PuzzleSolve>(&page),
        [
            json!({ "account": "alice", "angle": "fork", "id": "Fork01", "win": true, "rated": false })
        ]
    );
    page.click("puzzle-next");
    assert_eq!(page.on_board().as_deref(), Some("Fork02"));
    assert_eq!(
        page.label("puzzle-replay").as_deref(),
        Some("Replaying Fork mistakes · 2 of 2")
    );
    page.click("puzzle-next");
    assert_eq!(page.phase(), Phase::Exhausted);
    page.click("replay-done");
    assert!(!page.shows("puzzle-replay"));
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));

    // Stop leaves a replay at once.
    page.on_page(|page, _, cx| page.replay_mistakes(30, "fork", cx));
    assert!(page.shows("puzzle-replay"));
    page.click("replay-stop");
    assert!(!page.shows("puzzle-replay"));
    assert_eq!(page.on_board().as_deref(), Some("Puz01"));
}

/// A puzzle left after a wrong move is logged as the app quits, as another replacing it would
/// log it.
#[gpui_kit::test]
fn a_puzzle_left_unfinished_is_logged_at_quit(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![super::two_movers("Puz01")]);
    });
    page.play("d2d4");
    assert!(page.logged().is_empty());
    let quit = page.in_window(|_, cx| kchess_ui_app::quit::quit(cx));
    page.app.cx().foreground_executor().block_test(quit);
    let logged = page.logged();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0]["puzzle"]["id"], "Puz01");
    assert_eq!(logged[0]["win"], false);
}

/// A puzzle for Black is played with Black at the bottom.
#[gpui_kit::test]
fn a_black_puzzle_is_played_from_blacks_side(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(
            core,
            vec![puzzle(
                "Black01",
                "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq - 0 2",
                &["d8h4"],
            )],
        );
    });
    assert!(page.shows_label("Find the best move for black"));
    let board = page.read(PuzzlesPage::board);
    assert_eq!(
        page.read_with(|_, cx| board.read(cx).orientation()),
        shakmaty::Color::Black
    );
    page.click_square("d8", false);
    page.click_square("h4", false);
    assert!(page.shows_label("Puzzle solved"));
}

/// Signing out of the last account forgets the account, the rated mode and the tab; another
/// account left keeps the mode.
#[gpui_kit::test]
fn signing_out_forgets_the_account(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::PuzzleTrainMode;
    use kchess_ui_app::prefs::ViewPreference;
    let mut page = practice(cx);
    let kept = |page: &mut Page| {
        page.read_with(|_, cx| {
            let prefs = crate::prefs::get(cx);
            (
                prefs.puzzle_account.clone(),
                prefs.puzzle_mode,
                prefs.puzzle_tab.clone(),
            )
        })
    };
    let choose = |page: &mut Page| {
        page.in_window(|_, cx| {
            crate::prefs::set(cx, ViewPreference::PuzzleAccount(Some("bob".into())));
            crate::prefs::set(cx, ViewPreference::PuzzleMode(Some(PuzzleTrainMode::Rated)));
            crate::prefs::set(cx, ViewPreference::PuzzleTab(Some("history".into())));
        })
    };
    choose(&mut page);
    page.in_window(|_, cx| crate::signed_out(true, cx));
    assert_eq!(
        kept(&mut page),
        (None, Some(PuzzleTrainMode::Rated), Some("history".into()))
    );
    choose(&mut page);
    page.in_window(|_, cx| crate::signed_out(false, cx));
    assert_eq!(kept(&mut page), (None, None, None));
}
