use super::Harness;
use crate::pages::Page;

fn listed(app: &mut Harness, what: &str, ready: impl Fn(usize) -> bool) {
    app.wait_for(what, |_, cx| {
        crate::shell::view::<crate::pages::history::HistoryPage>(cx)
            .and_then(|page| page.read(cx).lichess_listed())
            .is_some_and(|(total, _)| ready(total))
    });
}

#[gpui_kit::test]
fn a_chesscom_player_is_synced_listed_counted_and_removed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open_settings("Accounts");
    assert!(!app.enabled("chesscom-add"), "nothing typed yet");
    app.click_label("Chess.com username");
    app.type_text("e2e_carol");
    app.click("chesscom-add");
    app.find("chesscom-sync-e2e_carol");

    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.click(("history-source", 2usize));
    listed(&mut app, "the Chess.com games", |total| total == 2);
    app.click(("lichess-game", 0usize));
    app.find("lichess-previous-game");
    app.click("go-back");
    app.find(("lichess-game", 0usize));

    app.open("Insights");
    app.wait_for("the Chess.com report", |_, cx| {
        crate::shell::view::<crate::pages::insights::InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.loaded()
                && page.query(cx).account == "e2e_carol@chess.com"
                && page.report_total() == Some(2.)
        })
    });

    app.open_settings("Accounts");
    app.click("chesscom-remove-e2e_carol");
    app.click("ok");
    app.wait_gone("chesscom-sync-e2e_carol");
    app.with_window(|window, cx| crate::shell::open(Page::History, window, cx));
    app.find("history-chesscom");
}
