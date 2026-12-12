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
