//! Books, where the whole app is needed: what is kept outlasts a restart, and a diagram goes on to
//! the board editor and the analysis board, the shell hiding Books as it does. The page alone,
//! over a scripted core, is tested in its crate (`crates/kchess-page-books/src/tests.rs`).

#[gpui_kit::test]
fn forward_reopens_the_book_left_with_back(cx: &mut gpui_kit::TestAppContext) {
    let mut app = super::Harness::start(cx);
    let dir = tempfile::tempdir().expect("test shelf");
    let path = dir.path().join("example.pdf");
    std::fs::write(&path, crate::pages::books::testing::book(&[&[], &[]])).expect("test book");
    app.with_window(|window, cx| crate::shell::open(crate::pages::Page::Books, window, cx));
    app.click("books-open-empty");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    app.find("books-next-page");
    app.click("go-back");
    app.find(("books-continue", 0usize));
    app.click("go-forward");
    app.find("books-next-page");
}
