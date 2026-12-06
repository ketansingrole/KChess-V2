//! Books, where the whole app is needed: what is kept outlasts a restart, and a diagram goes on to
//! the board editor and the analysis board, the shell hiding Books as it does. The page alone,
//! over a scripted core, is tested in its crate (`crates/kchess-page-books/src/tests.rs`).

use super::Harness;
use crate::pages::books::testing::{BACK_RANK, ENDING, ITALIAN, book};
use crate::pages::books::{BooksPage, diagram_id};

fn wait_for_fen(app: &mut Harness, fen: &str) {
    let fen = fen.to_string();
    app.wait_for(&format!("the board at {fen}"), move |_, cx| {
        crate::shell::view::<BooksPage>(cx).is_some_and(|page| page.read(cx).board_fen(cx) == fen)
    });
}

fn choose_file(app: &mut Harness, path: &std::path::Path) {
    app.wait_for_open_dialog();
    let chosen = path.to_path_buf();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![chosen]));
}

fn wait_for_label(app: &mut Harness, label: &str) {
    let named = label.to_string();
    app.wait_for(&format!("{label:?} shown"), move |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window.try_find_by_label(&named).is_some()
    });
}

/// What Books keeps outlasts a restart, through the profile's view preferences: the book open is
/// opened again on the page it was left on, its diagram on the board, and the shelf lists the
/// books opened, not one taken off it.
#[gpui_kit::test]
fn books_outlast_a_restart(cx: &mut gpui_kit::TestAppContext) {
    let folder = tempfile::tempdir().expect("a folder");
    let tactics = folder.path().join("Tactics.pdf");
    let endings = folder.path().join("Endings.pdf");
    std::fs::write(&tactics, book(&[&[ITALIAN, ENDING], &[], &[BACK_RANK]]))
        .expect("the book written");
    std::fs::write(&endings, book(&[&[], &[ENDING]])).expect("the book written");

    let mut app = Harness::start(cx);
    app.open("Books");
    app.click("books-open-empty");
    choose_file(&mut app, &endings);
    wait_for_label(&mut app, "Diagram 1 on page 2");
    app.click("books-close");
    app.click_label("Actions for Endings");
    app.click_label("Remove from list");
    app.wait_for("Endings taken off the list", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window.try_find_by_label("Continue Endings").is_none()
    });

    app.click("books-open-empty");
    choose_file(&mut app, &tactics);
    wait_for_label(&mut app, "Diagram 2 on page 1");
    app.click(diagram_id(0, 0));
    wait_for_fen(&mut app, ITALIAN);
    app.click("books-next-diagram");
    wait_for_fen(&mut app, ENDING);
    app.click("books-next-diagram");
    wait_for_fen(&mut app, BACK_RANK);

    // Reopened, the book is open on the page it was left on, its diagram set up again.
    let mut app = app.restart();
    app.open("Books");
    app.wait_for("the book reopened on its third page", |window, cx| {
        use gpui_kit::test::TestQueryExt as _;
        window.try_find_by_label("Diagram 1 on page 3").is_some()
            && crate::shell::view::<BooksPage>(cx).is_some_and(|page| page.read(cx).page() == 2)
    });
    wait_for_fen(&mut app, BACK_RANK);

    // The shelf lists the book kept, not the one taken off.
    app.click("books-close");
    wait_for_label(&mut app, "Continue Tactics");
    assert!(app.with_window(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window.try_find_by_label("Continue Endings").is_none()
    }));
}

/// Edit position and Analyse take the board's position to the board editor and the analysis
/// board. Each once aborted KChess: the switch hid the Books page while its own click was still
/// updating it.
#[gpui_kit::test]
fn a_diagram_goes_on_to_the_editor_and_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("Tactics.pdf");
    std::fs::write(&path, book(&[&[ITALIAN]])).expect("the book written");
    let mut app = Harness::start(cx);
    app.open("Books");
    app.click("books-open-empty");
    choose_file(&mut app, &path);
    wait_for_label(&mut app, "Diagram 1 on page 1");
    app.click(diagram_id(0, 0));
    wait_for_fen(&mut app, ITALIAN);

    app.click("books-edit");
    app.wait_for_page(crate::pages::Page::Editor);
    app.wait_for("the diagram in the editor", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .try_find_by_label("FEN")
            .is_some_and(|fen| fen.value() == Some(ITALIAN))
    });

    app.open("Books");
    wait_for_fen(&mut app, ITALIAN);
    app.click("books-analyse");
    app.wait_for_page(crate::pages::Page::Analysis);
    app.wait_for("the diagram on the analysis board", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).shown_fen() == ITALIAN)
    });
}
