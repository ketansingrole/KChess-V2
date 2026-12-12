//! Openings, browsed and drilled offline: the names come with the app, only the explorer's
//! statistics need a Lichess account. The page alone is tested in its crate
//! (`kchess-page-openings`); here are what needs the whole app: the openings kept over a
//! restart, the lines trained on Practice, analysed and opened from Quick Pick, and the explorer
//! over a stand-in Lichess.

#[gpui_kit::test]
fn forward_reopens_an_opening_line(cx: &mut gpui_kit::TestAppContext) {
    let mut app = super::Harness::start(cx);
    app.open("Openings");
    app.with_window(|window, cx| {
        let page =
            crate::shell::view::<crate::pages::openings::OpeningsPage>(cx).expect("Openings");
        page.update(cx, |page, cx| {
            page.show_line(Some(vec!["e2e4".into(), "c7c5".into()]), window, cx)
        });
    });
    app.find("openings-flip");
    app.click("go-back");
    app.wait_gone("openings-flip");
    app.click("go-forward");
    app.find("openings-flip");
}
