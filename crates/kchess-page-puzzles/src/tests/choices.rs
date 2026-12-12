use super::train::deal;
use super::{Page, Tab, mate_in_one, open};

fn practice(cx: &mut gpui_kit::TestAppContext) -> Page {
    open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01"), mate_in_one("Puz02")]);
    })
}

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
                prefs.puzzle_tab,
            )
        })
    };
    let choose = |page: &mut Page| {
        page.in_window(|_, cx| {
            crate::prefs::set(cx, ViewPreference::PuzzleAccount(Some("bob".into())));
            crate::prefs::set(cx, ViewPreference::PuzzleMode(Some(PuzzleTrainMode::Rated)));
            crate::prefs::set(cx, ViewPreference::PuzzleTab(Some(crate::Tab::History)));
        })
    };
    choose(&mut page);
    page.in_window(|_, cx| crate::signed_out(true, cx));
    assert_eq!(
        kept(&mut page),
        (
            None,
            Some(PuzzleTrainMode::Rated),
            Some(crate::Tab::History)
        )
    );
    choose(&mut page);
    page.in_window(|_, cx| crate::signed_out(false, cx));
    assert_eq!(kept(&mut page), (None, None, None));
}
