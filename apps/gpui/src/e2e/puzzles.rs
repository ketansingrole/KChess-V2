//! Puzzles with no Lichess account, Lichess out of reach and no puzzle database downloaded.

use super::Harness;

fn puzzles(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    app
}

/// Open a tab of the page.
pub(super) fn tab(app: &mut Harness, tab: crate::pages::puzzles::Tab) {
    app.click(super::tab("puzzle-tabs", tab));
    assert_eq!(
        app.find(super::tab("puzzle-tabs", tab)).selected(),
        Some(true)
    );
}

/// Wait until a mode's pill is (not) the chosen one.
fn wait_for_mode(app: &mut Harness, index: usize, chosen: bool) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("mode {index} chosen: {chosen}"), |window, _| {
        window
            .try_find(("puzzle-mode", index))
            .is_some_and(|pill| pill.selected() == Some(chosen))
    });
}

/// A wrong move dragged on the board goes back, so the right one can be tried at once. The piece
/// stayed where it was dropped: the position had not changed, so nothing put it back, and the
/// board showed the opponent to move with no way to go on.
#[gpui_kit::test]
fn a_wrong_move_goes_back_and_the_right_one_still_plays(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    app.online();
    app.cx.update(|cx| {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::PuzzleAngle(Some(
                super::fake_lichess::TRAINED_THEME.into(),
            )),
        );
    });
    app.open("Puzzles");
    app.wait_for("the puzzle to be playable", |window, _| {
        window
            .try_find("puzzle-hint")
            .is_some_and(|hint| hint.disabled() != Some(true))
    });
    // Bxf7+ is legal but not the solution (Qxf7#).
    app.drag_square("c4", "f7", true);
    assert_eq!(app.square_name("c4"), "c4, white bishop");
    assert_eq!(app.square_name("f7"), "f7, black pawn");
    app.drag_square("h5", "f7", true);
    assert_eq!(app.square_name("f7"), "f7, white queen");
    assert_eq!(app.square_name("h5"), "h5, empty");
}

/// At each window wide enough to put the panel beside the board, the panel `id` ends level with
/// the board's column: the board and the rows around it, the move box last.
pub(super) fn panel_ends_with_the_board(app: &mut Harness, id: &'static str) {
    panel_ends_with_column(app, id, "puzzle-column");
}

/// `panel_ends_with_the_board` for a page whose board's column is `column`.
pub(super) fn panel_ends_with_column(app: &mut Harness, id: &'static str, column: &'static str) {
    use gpui_kit::{px, size};
    for (width, height) in &super::SIZES[1..] {
        app.cx
            .simulate_window_resize(app.window, size(px(*width), px(*height)));
        app.settle();
        let panel = app.find(id).bounds();
        let column = app.find(column).bounds();
        assert!(
            (panel.bottom() - column.bottom()).abs() <= px(1.),
            "{id} ends at {:?}, the board's column at {:?}, at {width}×{height}",
            panel.bottom(),
            column.bottom()
        );
    }
}

