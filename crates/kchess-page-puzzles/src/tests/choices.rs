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
