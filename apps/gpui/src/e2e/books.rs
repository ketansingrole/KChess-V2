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

