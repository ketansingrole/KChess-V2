//! The analysis board and the board editor.

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

use super::Harness;

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn analysis(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    app.find("chess-board");
    app
}

fn editor(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Board editor");
    app.find("chess-board");
    wait_for_fen(&mut app, START_FEN);
    app
}

/// Import a FEN or PGN through the analysis board's dialog, and let it close if it will.
pub(super) fn import(app: &mut Harness, text: &str) {
    app.click("analysis-import");
    app.fill_in_dialog("FEN, PGN or Lichess link", text);
    app.click("import-run");
    app.settle();
}

fn selected(app: &mut Harness, path: &str) -> Option<bool> {
    app.find(format!("tree-{path}")).selected()
}

/// Wait until the editor's FEN box (or any input with this label) holds `expected`.
fn wait_for_fen(app: &mut Harness, expected: &str) {
    app.wait_for(&format!("the FEN {expected:?}"), |window, _| {
        window
            .try_find_by_label("FEN")
            .is_some_and(|fen| fen.value() == Some(expected))
    });
}

/// Set the editor's board to the position Set the board names `name`, found by searching for it.
fn set_board(app: &mut Harness, name: &str) {
    app.click_label("Set the board");
    app.type_text(name);
    app.press("enter");
    app.settle();
}

fn clipboard(app: &mut Harness) -> Option<String> {
    app.cx.read_from_clipboard().and_then(|item| item.text())
}

/// The main line's first move as the sheet draws it: the row's height, and where the number
/// column starts in the sheet, how wide it is and where the move follows it.
fn sheet_geometry(
    app: &mut Harness,
    sheet: &'static str,
    number: impl Into<gpui_kit::ElementId>,
    first: impl Into<gpui_kit::ElementId>,
) -> [gpui_kit::Pixels; 4] {
    let sheet = app.find(sheet).bounds();
    let number = app.find(number).bounds();
    let first = app.find(first).bounds();
    [
        first.size.height,
        number.origin.x - sheet.origin.x,
        number.size.width,
        first.origin.x - number.origin.x,
    ]
}

/// The analysis board flowed its main line as a paragraph of moves while every game page listed
/// them on a scoresheet, so one game looked different on each page: its rows are now as high and
/// its numbers in the same column as on a game page's sheet.
#[gpui_kit::test]
fn the_main_line_is_the_game_pages_scoresheet(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    let analysis = sheet_geometry(&mut app, "analysis-sheet", "tree-number-e2e4", "tree-e2e4");

    app.open("Over the board");
    super::local::wait_resumed(&mut app);
    super::local::type_moves(&mut app, &["e4"]);
    let played = sheet_geometry(
        &mut app,
        "local-moves",
        ("move-number", 0usize),
        ("move", 0usize),
    );
    assert_eq!(analysis, played);
}

/// The move list names the opening the moves up to the shown one reached, as the game pages do,
/// and not once Settings hide opening names.
#[gpui_kit::test]
fn the_move_list_names_the_opening(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.drag_square("e7", "e5", true);
    app.drag_square("g1", "f3", true);
    assert_eq!(
        app.find("analysis-opening").label(),
        Some("C40 King's Knight Opening")
    );
    // Back a move: the opening as it stood then.
    app.press("left");
    assert_eq!(
        app.find("analysis-opening").label(),
        Some("C20 King's Pawn Game")
    );
    app.cx
        .update(|cx| crate::settings::change(cx, |s| s.frontend.show_opening_name = false));
    app.wait_for("the name to go", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("analysis-opening").is_none()
    });
}

#[gpui_kit::test]
fn moves_played_on_the_board_fill_the_move_list(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    app.drag_square("e7", "e5", true);
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
    assert_eq!(selected(&mut app, "e2e4"), Some(false));
}

/// The analysis board played no sound at all. A move played on it sounds, a capture as a
/// capture, and so does a step one move forward; loading a game, stepping back and jumping along
/// the moves stay silent.
#[gpui_kit::test]
fn moves_played_and_stepped_forward_sound(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::{Played, Sound};
    let mut app = analysis(cx);
    app.cx.update(|cx| cx.set_global(Played::default()));
    let silent: [Sound; 0] = [];
    let heard = |app: &mut Harness| {
        app.cx
            .update(|cx| std::mem::take(&mut cx.global_mut::<Played>().0))
    };

    import(&mut app, "1. e4 d5 *");
    assert_eq!(heard(&mut app), silent);
    app.press("right");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    assert_eq!(heard(&mut app), [Sound::Move]);
    app.click("tree-e2e4 d7d5");
    assert_eq!(heard(&mut app), [Sound::Move]);
    app.drag_square("e4", "d5", true);
    assert_eq!(selected(&mut app, "e2e4 d7d5 e4d5"), Some(true));
    assert_eq!(heard(&mut app), [Sound::Capture]);

    app.press("left");
    app.press("home");
    app.press("end");
    app.click("tree-e2e4");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    assert_eq!(heard(&mut app), silent);
}

#[gpui_kit::test]
fn typed_moves_are_stepped_through_with_the_controls(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    assert!(!app.enabled("analysis-back") && !app.enabled("analysis-forward"));
    app.click_label("Enter a chess move in SAN or UCI");
    for text in ["e4", "e7e5", "Nf3"] {
        app.type_text(text);
        app.press("enter");
    }
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
    assert!(!app.enabled("analysis-forward"));

    app.click("analysis-back");
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
    app.click("analysis-start");
    assert!(!app.enabled("analysis-start"));
    assert_eq!(selected(&mut app, "e2e4"), Some(false));
    app.click("analysis-forward");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    app.click("analysis-end");
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
}

#[gpui_kit::test]
fn the_arrow_keys_step_through_the_moves(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    app.click("tree-e2e4 e7e5 g1f3");
    app.press("left");
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
    app.press("left");
    app.press("left");
    assert!(!app.enabled("analysis-back"));
    app.press("right");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    // Down goes to the end of the line, up to the start.
    app.press("down");
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
    app.press("up");
    assert!(!app.enabled("analysis-back"));
    // End and Home do the same.
    app.press("end");
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
    app.press("home");
    assert!(!app.enabled("analysis-back"));
}

/// Drawing never asks the system about the microphone. The voice bar read the whole microphone
/// state for its Privacy settings link on every frame, and on macOS that asks the privacy
/// service (about 6 ms), which took the analysis board's frames from 1.4 to 9 ms while it
/// stepped through a game.
#[gpui_kit::test]
fn stepping_through_moves_never_asks_the_system_about_the_microphone(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    let before = crate::microphone::host_reads();
    for key in ["left", "left", "right", "home", "end"] {
        app.press(key);
    }
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
    assert_eq!(
        crate::microphone::host_reads() - before,
        0,
        "frames drawn while stepping asked the system about the microphone"
    );
}

/// A promotion from the keyboard: the cursor walks from e2 to the pawn on a7, Enter picks it up,
/// Up and Enter play it to a8, and the picker takes the arrows and Enter (Down from the queen
/// is the knight, under it in the column). The keys the board does not take still reach the page.
#[gpui_kit::test]
fn a_pawn_is_promoted_from_the_keyboard(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    app.tab_to_board();
    for key in ["up", "up", "up", "up", "up", "left", "left", "left", "left"] {
        app.press(key);
    }
    assert_eq!(app.square_name("a7"), "a7, white pawn");
    let a7 = ("square", usize::from(shakmaty::Square::A7));
    app.press("enter");
    assert_eq!(app.find(a7).selected(), Some(true));
    // A square the pawn cannot reach lets go of it, as a click there does.
    app.press("right");
    assert_eq!(app.square_name("b7"), "b7, empty");
    app.press("enter");
    assert_eq!(app.find(a7).selected(), Some(false));
    app.press("left");
    app.press("enter");
    app.press("up");
    assert_eq!(app.square_name("a8"), "a8, empty, legal move");
    app.press("enter");
    app.find("promotion-choices");
    assert_eq!(app.find("Queen").selected(), Some(true));
    app.press("down");
    assert_eq!(app.find("Knight").selected(), Some(true));
    app.press("enter");
    assert_eq!(selected(&mut app, "a7a8n"), Some(true));
    assert_eq!(app.square_name("a8"), "a8, white knight");
    // F turns the board and Home goes back to the start: the board hands them to the page.
    let board = app.find("chess-board").bounds();
    let a8 = app
        .find(("square", usize::from(shakmaty::Square::A8)))
        .bounds();
    assert!(a8.top() < board.center().y);
    app.press("f");
    let a8 = app
        .find(("square", usize::from(shakmaty::Square::A8)))
        .bounds();
    assert!(a8.top() > board.center().y, "the board is turned");
    app.press("home");
    assert!(!app.enabled("analysis-back"));
}

#[gpui_kit::test]
fn shift_and_the_arrows_go_into_and_out_of_a_variation(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 (1... c5 2. Nf3 d6) 2. Nf3 *");
    app.click("tree-e2e4");
    app.press("shift-right");
    assert_eq!(selected(&mut app, "e2e4 c7c5"), Some(true));
    app.press("right");
    app.press("right");
    assert_eq!(selected(&mut app, "e2e4 c7c5 g1f3 d7d6"), Some(true));
    app.press("shift-left");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    // On the main line there is nothing to leave.
    app.press("right");
    app.press("shift-left");
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
}

#[gpui_kit::test]
fn e_shows_the_explorer_and_the_moves_again(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 *");
    app.click("tree-e2e4");
    app.press("e");
    assert_eq!(app.find("Explorer").selected(), Some(true));
    app.press("e");
    assert_eq!(app.find("Moves").selected(), Some(true));
}

#[gpui_kit::test]
fn variations_are_kept_and_a_move_into_one_starts_another(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 *");
    for path in ["e2e4 e7e5 g1f3 b8c6", "e2e4 c7c5", "e2e4 c7c5 g1f3"] {
        app.find(format!("tree-{path}"));
    }
    app.click("tree-e2e4 c7c5");
    assert_eq!(selected(&mut app, "e2e4 c7c5"), Some(true));
    app.click("analysis-back");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));

    // A third reply to 1. e4 becomes another variation; the others stay.
    app.drag_square("d7", "d5", true);
    assert_eq!(selected(&mut app, "e2e4 d7d5"), Some(true));
    app.find("tree-e2e4 e7e5 g1f3 b8c6");
    app.find("tree-e2e4 c7c5 g1f3");
}

#[gpui_kit::test]
fn an_import_that_cannot_be_read_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    // An illegal move, and a side with seventeen pieces.
    import(&mut app, "1. e4 e5 2. Ke5 *");
    assert!(app.shows("import-run"), "the dialog stays for a correction");
    app.fill_in_dialog(
        "FEN, PGN or Lichess link",
        "rnbqkbnr/pppppppp/8/8/3q4/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    );
    app.click("import-run");
    app.settle();
    assert!(app.shows("import-run"));
    assert!(!app.shows("tree-e2e4"));

    // A valid position closes it, and play goes on from there: only this king can reach d2.
    app.fill_in_dialog(
        "FEN, PGN or Lichess link",
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
    );
    app.click("import-run");
    // The dialog closes on the core's answer, which a loaded runner gives after any fixed wait.
    app.wait_gone("import-run");
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Kd2");
    app.press("enter");
    app.find("tree-e1d2");
}

#[gpui_kit::test]
fn a_comment_and_an_annotation_stay_with_the_move(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    assert!(!app.shows("glyph-2"), "the start has no move to annotate");
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.click("add-comment");
    app.type_text("Keep this annotation.");
    app.click("glyph-2");
    assert_eq!(
        app.find("comment-e2e4").label(),
        Some("Keep this annotation.")
    );
    assert_eq!(app.find("glyph-2").checked(), Some(true));
    // The board marks the move with it too, on the square it went to.
    assert_eq!(app.find("board-badge").label(), Some("?"));

    // The same glyph again takes it off; another replaces it.
    app.click("glyph-2");
    assert_eq!(app.find("glyph-2").checked(), Some(false));
    app.wait_gone("board-badge");
    app.click("glyph-1");
    app.click("glyph-4");
    assert_eq!(app.find("glyph-1").checked(), Some(false));
    assert_eq!(app.find("glyph-4").checked(), Some(true));
    assert_eq!(app.find("board-badge").label(), Some("??"));
}

/// ⌘Z and ⇧⌘Z (Ctrl+Z, Ctrl+Y) undo and redo the tree's edits, a comment's typing as one step,
/// and the board's ⋯ menu offers them too. A new document starts with nothing to undo.
#[gpui_kit::test]
fn edits_are_undone_and_redone(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 (2. Bc4) *");
    let undo = |app: &mut Harness| app.press("secondary-z");
    let redo = |app: &mut Harness| app.press("shift-secondary-z");
    // The import is where the history starts: Undo does nothing, and the menu stays open
    // until Escape (a click meant for the moves under it chose one of its items instead).
    app.click("analysis-more");
    app.click_label("Undo");
    app.find("tree-e2e4 e7e5 g1f3");
    app.press("escape");
    app.wait_gone("popup-menu");

    // A comment, typed letter by letter, is one step.
    app.click("tree-e2e4 e7e5");
    app.click("add-comment");
    app.type_text("Symmetrical.");
    app.find("comment-e2e4 e7e5");
    app.click("chess-board");
    undo(&mut app);
    app.wait_gone("comment-e2e4 e7e5");
    redo(&mut app);
    app.find("comment-e2e4 e7e5");

    // A promotion, then a deletion, undone in turn and redone.
    app.click("tree-e2e4 e7e5 f1c4");
    app.click("analysis-more");
    app.click_label("Make main line");
    app.click("analysis-more");
    app.click_label("Delete from here");
    app.wait_gone("tree-e2e4 e7e5 f1c4");
    undo(&mut app);
    app.find("tree-e2e4 e7e5 f1c4");
    assert_eq!(selected(&mut app, "e2e4 e7e5 f1c4"), Some(true));
    assert!(app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).pgn().contains("2. Bc4 ( 2. Nf3 )"))
    }));
    undo(&mut app);
    assert!(app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).pgn().contains("2. Nf3 ( 2. Bc4 )"))
    }));
    redo(&mut app);
    redo(&mut app);
    app.wait_gone("tree-e2e4 e7e5 f1c4");

    // A move played after an undo drops what could be redone.
    undo(&mut app);
    app.find("tree-e2e4 e7e5 f1c4");
    app.click_square("g8", true);
    app.click_square("f6", true);
    app.find("tree-e2e4 e7e5 f1c4 g8f6");
    redo(&mut app);
    app.find("tree-e2e4 e7e5 f1c4");
    undo(&mut app);
    app.wait_gone("tree-e2e4 e7e5 f1c4 g8f6");
}

#[gpui_kit::test]
fn the_analysis_with_its_comments_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    app.click("tree-e2e4 e7e5");
    app.click("add-comment");
    app.type_text("Symmetrical.");
    app.find("comment-e2e4 e7e5");

    let mut app = app.restart();
    app.open("Analysis board");
    app.find("tree-e2e4 e7e5 g1f3");
    assert_eq!(app.find("comment-e2e4 e7e5").label(), Some("Symmetrical."));
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
}

/// 2026-11-20: moves put on the board while its saved session was still being read were lost
/// when the app quit before the read answered, as the quit saved nothing until it had (four
/// restart tests failed so with the read slowed). The quit now saves once the read is in.
#[gpui_kit::test]
fn moves_from_before_the_read_are_saved_when_the_app_quits_first(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::game::session::{Resumes, SessionSaver};
    let mut app = analysis(cx);
    let board = app.with_window(|window, cx| {
        crate::shell::made::<crate::pages::analysis::AnalysisPage>(window, cx)
            .expect("the analysis board")
    });
    app.wait_for("the board's saved session to be read", |_, cx| {
        board.update(cx, |page, _| page.saver().loaded())
    });
    // As on a slow profile: the read has not answered yet.
    app.cx
        .update(|cx| board.update(cx, |page, _| page.saver().forget()));
    import(&mut app, "1. e4 e5 2. Nf3 *");
    app.find("tree-e2e4 e7e5 g1f3");

    let mut app = app.restart_while_quitting(|app| {
        app.with_window(|window, cx| {
            board.update(cx, |page, cx| SessionSaver::answer(page, window, cx))
        })
    });
    app.open("Analysis board");
    app.find("tree-e2e4 e7e5 g1f3");
}

#[gpui_kit::test]
fn moves_are_deleted_from_here_and_a_new_analysis_starts_empty(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    app.click("tree-e2e4 e7e5");

    // Deleting asks nothing: its notice's Undo brings the moves back.
    app.click("analysis-more");
    app.click_label("Delete from here");
    app.find("tree-e2e4");
    app.wait_for("the deleted moves to go", |window, _| {
        window.try_find("tree-e2e4 e7e5").is_none()
    });
    assert!(!app.shows("tree-e2e4 e7e5 g1f3"));
    app.click("undo-delete-moves");
    app.find("tree-e2e4 e7e5 g1f3");
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));

    app.click("analysis-more");
    app.click_label("Delete from here");
    app.wait_for("the deleted moves to go", |window, _| {
        window.try_find("tree-e2e4 e7e5").is_none()
    });

    app.click("analysis-more");
    app.click_label("New analysis");
    app.wait_for("the board to be empty", |window, _| {
        window.try_find("tree-e2e4").is_none()
    });
}

/// ⌘N starts a new analysis board, asking first when its moves would be lost.
#[gpui_kit::test]
fn new_starts_an_empty_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 *");
    app.press("secondary-n");
    app.click_label("Replace");
    app.wait_for("the board to be empty", |window, _| {
        window.try_find("tree-e2e4").is_none()
    });
}

/// Backspace (or Delete) on the board deletes from the move shown, as the move's menu does, and
/// ⌘Z brings the moves back.
#[gpui_kit::test]
fn backspace_deletes_from_the_move_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    app.click("tree-e2e4 e7e5");
    app.press("backspace");
    app.wait_for("the deleted moves to go", |window, _| {
        window.try_find("tree-e2e4 e7e5").is_none()
    });
    app.find("tree-e2e4");
    app.press("secondary-z");
    app.find("tree-e2e4 e7e5 g1f3");
    app.click("tree-e2e4 e7e5 g1f3");
    app.press("delete");
    app.wait_for("the last move to go", |window, _| {
        window.try_find("tree-e2e4 e7e5 g1f3").is_none()
    });
    app.find("tree-e2e4 e7e5");
}

#[gpui_kit::test]
fn a_variation_can_be_made_the_main_line(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 (1... c5) *");
    app.click("tree-e2e4 c7c5");
    app.click("analysis-more");
    app.click_label("Make main line");
    // The PGN now has c5 as the game's move and e5 as the variation.
    app.click("analysis-more");
    app.click_label("Copy PGN");
    let pgn = clipboard(&mut app).expect("a copied PGN");
    assert!(pgn.contains("1. e4 c5 ( 1... e5 )"), "{pgn}");
}

#[gpui_kit::test]
fn the_tool_under_the_engine_is_chosen_and_remembered(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    assert_eq!(app.find("Moves").selected(), Some(true));
    app.click("Review");
    assert_eq!(app.find("Review").selected(), Some(true));
    assert_eq!(app.find("Moves").selected(), Some(false));
    let mut app = app.restart();
    app.open("Analysis board");
    assert_eq!(app.find("Review").selected(), Some(true));
}

/// The board and the engine's status hold still as the engine turns off and on. Regression: the
/// board moved 8 px left when the evaluation bar went, its place kept without the gap after it,
/// and the status 16 px left when the spinner's place went with the engine.
#[gpui_kit::test]
fn the_engine_can_be_switched_off_and_on(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    assert_eq!(app.find("engine-on").checked(), Some(true));
    let at = |app: &mut Harness| {
        (
            app.find("analysis-board").bounds().origin,
            app.find("engine-status").bounds().origin.x,
        )
    };
    let on = at(&mut app);
    app.click("engine-on");
    assert_eq!(app.find("engine-on").checked(), Some(false));
    assert_eq!(at(&mut app), on, "the board and the status hold still");
    app.click("engine-on");
    assert_eq!(app.find("engine-on").checked(), Some(true));
}

/// Regression: the engine lines still to come read as a bare "…", like text cut short. The
/// scripted engine sends one line of the three shown: the other two hold their rows as
/// placeholders, named as lines still calculating, each as tall as a line.
#[gpui_kit::test]
fn engine_lines_still_to_come_hold_their_rows(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    wait_for_search(&mut app);
    let heights: Vec<_> = [1usize, 2]
        .into_iter()
        .map(|index| {
            let pending = app.find(("pv-pending", index));
            assert_eq!(pending.label(), Some("Line still calculating"));
            pending.bounds().size.height
        })
        .collect();
    assert_eq!(
        heights[0], heights[1],
        "both placeholders are a line's height"
    );
    assert!(
        !app.shows(("pv-pending", 0usize)),
        "the line that came is shown"
    );
}

/// A move of an engine line shows the position it reaches at once, and the one preview stays as
/// the pointer crosses to the next move and the gap between them, moving on to that move, until
/// the pointer leaves the lines. Regression: each move had its own tooltip, half a second late,
/// which closed and opened again at every move crossed.
#[gpui_kit::test]
fn an_engine_line_previews_each_move_under_the_pointer(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    wait_for_search(&mut app);
    let first = app.find("pv-0-0").bounds();
    let second = app.find("pv-0-1").bounds();
    assert!(!app.shows("pv-preview"));
    // No time passes: the preview is there on the move itself.
    app.move_mouse(first.center());
    let shown = app.find("pv-preview").bounds();
    let named = |app: &mut Harness, at: usize| {
        let id = gpui_kit::SharedString::from(format!("pv-0-{at}"));
        let played = app.find(id).label().map(str::to_string);
        format!("Position after {}", played.expect("a move is named"))
    };
    let after_first = named(&mut app, 0);
    assert_eq!(app.find("pv-preview").label(), Some(after_first.as_str()));
    // Between the two moves: the same preview, where it was.
    app.move_mouse(gpui_kit::point(
        second.left() - gpui_kit::px(0.5),
        second.center().y,
    ));
    assert_eq!(app.find("pv-preview").bounds(), shown);
    assert_eq!(app.find("pv-preview").label(), Some(after_first.as_str()));
    // On the second move, it shows that move, where it was.
    app.move_mouse(second.center());
    let after_second = named(&mut app, 1);
    assert_eq!(app.find("pv-preview").label(), Some(after_second.as_str()));
    assert_eq!(app.find("pv-preview").bounds(), shown, "it holds still");
    // Off the lines, it goes.
    app.move_mouse(gpui_kit::point(
        first.left(),
        first.top() - gpui_kit::px(60.),
    ));
    app.wait_gone("pv-preview");
}

/// Show threat's hint, "The opponent's best move if it were their turn (X)", once ran past the
/// engine settings popover's right edge, cut off: its column took the hint's width rather than
/// what the switch left it.
#[gpui_kit::test]
fn the_engine_settings_stay_inside_their_popover(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    app.click_label("Engine settings");
    let mut edge = None;
    app.wait_for("the engine settings", |window, _| {
        edge = window
            .try_find_by_label("Engine lines")
            .map(|lines| lines.bounds().right());
        edge.is_some()
    });
    let edge = edge.expect("found");
    for (title, switch) in [
        ("Infinite analysis", "infinite"),
        ("Show engine arrows", "arrows"),
        ("Show threat", "threat"),
        ("Lichess cloud evaluation", "cloud"),
    ] {
        let right = app
            .find(gpui_kit::ElementId::NamedChild(
                std::sync::Arc::new("setting-title".into()),
                title.into(),
            ))
            .bounds()
            .right();
        assert!(
            right <= edge + gpui_kit::px(0.5),
            "{title} ends at {right:?}, past the popover's {edge:?}"
        );
        // Regression: the switches led their rows, while the list of lines under them ended its
        // own. Each switch now ends its row, after its title, as in Settings.
        let switch = app.find(switch).bounds();
        assert!(
            switch.left() >= right,
            "{title}'s switch {switch:?} follows its title"
        );
        assert!(
            (switch.right() - edge).abs() <= gpui_kit::px(0.5),
            "{title}'s switch ends at {:?}, where the lines' list ends ({edge:?})",
            switch.right()
        );
    }
}

/// A switch in the engine settings brings up an Undo that turns it back, kept by the profile.
#[gpui_kit::test]
fn an_engine_setting_changed_in_its_popover_can_be_undone(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    app.click_label("Engine settings");
    // The popover's switch is found by its name, which its row's title shares.
    let switch = |app: &mut Harness| {
        let mut found = None;
        app.wait_for("the Infinite analysis switch", |window, _| {
            found = window
                .find_all_by_label("Infinite analysis")
                .into_iter()
                .find(|element| element.visible() && element.checked().is_some());
            found.is_some()
        });
        found.expect("found")
    };
    let infinite = |app: &mut Harness| switch(app).checked();
    assert_eq!(infinite(&mut app), Some(false));
    let at = switch(&mut app).bounds().center();
    app.click_point(at);
    app.wait_for_view_preference(crate::prefs::ViewPreference::AnalysisInfinite(Some(true)));
    app.click(kchess_ui_app::setting_notice::UNDO);
    app.wait_for_view_preference(crate::prefs::ViewPreference::AnalysisInfinite(Some(false)));
    // A press on the notice is outside the popover, which closes.
    app.click_label("Engine settings");
    assert_eq!(infinite(&mut app), Some(false));
}

/// Each command said on the analysis board does what its words say.
#[gpui_kit::test]
fn commands_said_aloud_step_flip_and_switch_the_engine(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    let page = app.with_window(|_, cx| crate::shell::view::<AnalysisPage>(cx).expect("the page"));
    let say = |app: &mut Harness, text: &str| {
        app.cx
            .update(|cx| page.update(cx, |page, cx| page.hear_for_test(text, cx)));
        app.cx.run_until_parked();
    };
    say(&mut app, "last move");
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
    say(&mut app, "go back");
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
    say(&mut app, "go to start");
    assert_eq!(selected(&mut app, "e2e4"), Some(false));
    say(&mut app, "next");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    say(&mut app, "flip board");
    let orientation = app.cx.update(|cx| page.read(cx).orientation_for_test());
    assert_eq!(orientation, shakmaty::Color::Black);
    let engine = app.cx.update(|cx| AnalysisPage::engine_on(cx));
    say(&mut app, "toggle engine");
    assert_eq!(app.cx.update(|cx| AnalysisPage::engine_on(cx)), !engine);
}

/// A move and a command said on the board reach the voice history as said there, with what
/// became of each.
#[gpui_kit::test]
fn phrases_said_on_the_board_reach_the_voice_history(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    use kchess_contracts::check::VoiceLimit;
    use kchess_contracts::types::{VoiceOutcome, VoiceSource};
    let mut app = analysis(cx);
    app.cx
        .update(|cx| crate::settings::change(cx, |s| s.core.voice_history = true));
    let page = app.with_window(|_, cx| crate::shell::view::<AnalysisPage>(cx).expect("the page"));
    for text in ["e four", "flip board"] {
        app.cx
            .update(|cx| page.update(cx, |page, cx| page.hear_for_test(text, cx)));
        app.cx.run_until_parked();
    }
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    // Each phrase reaches the core on its own thread, after the page has moved on: wait for both
    // (macOS CI, 2026-11-21: read with the second still on its way).
    let started = std::time::Instant::now();
    let mut logged = loop {
        let logged = app.request(kchess_contracts::calls::VoiceHistory {
            limit: VoiceLimit(10),
        });
        if logged.len() >= 2 || started.elapsed() > super::TIMEOUT {
            break logged;
        }
        app.tick();
    };
    logged.sort_by_key(|attempt| attempt.id);
    let logged: Vec<_> = logged
        .iter()
        .map(|attempt| {
            let input = &attempt.input;
            (input.source, input.outcome, input.parsed.as_deref())
        })
        .collect();
    assert_eq!(
        logged,
        [
            (VoiceSource::Analysis, VoiceOutcome::Played, Some("e4")),
            (VoiceSource::Analysis, VoiceOutcome::Command, Some("flip")),
        ]
    );
}

#[gpui_kit::test]
fn the_board_can_be_flipped_and_still_takes_moves(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    app.click("analysis-flip");
    app.click_square("e2", false);
    app.click_square("e4", false);
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
}

/// What each side has won shows by the board as in a game: the far side's above it, the near
/// side's below, and nothing while the material is even.
#[gpui_kit::test]
fn the_material_won_shows_by_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 d5 2. exd5 *");
    app.click("tree-e2e4 d7d5 e4d5");
    // White took a pawn, and White is at the bottom.
    app.find("analysis-material-near");
    assert!(!app.shows("analysis-material-far"));
    app.click("analysis-flip");
    app.find("analysis-material-far");
    assert!(!app.shows("analysis-material-near"));
    app.click("tree-e2e4");
    app.wait_gone("analysis-material-far");
    assert!(!app.shows("analysis-material-near"));
}

#[gpui_kit::test]
fn a_position_can_be_taken_from_the_analysis_board_to_the_editor(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = analysis(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.click("analysis-more");
    app.click_label("Edit this position");
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
    );
    assert_eq!(app.find(("editor-turn", 1usize)).selected(), Some(true));
}

#[gpui_kit::test]
fn the_editor_starts_from_the_standard_position(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
    assert!(app.enabled("analyse-position"));
    assert_eq!(app.find(("editor-turn", 0usize)).selected(), Some(true));
    for key in ["K", "Q", "k", "q"] {
        assert_eq!(app.find(format!("castling-{key}")).checked(), Some(true));
    }
}

/// Set the board sets up an opening as the Openings page lists it and an endgame Practice
/// drills, side to move and castling with them, and shows no choice after: the same one sets the
/// edited board up again.
#[gpui_kit::test]
fn set_the_board_sets_up_an_opening_and_an_endgame(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    set_board(&mut app, "Ruy Lopez");
    wait_for_fen(
        &mut app,
        "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1",
    );
    assert_eq!(app.find(("editor-turn", 1usize)).selected(), Some(true));
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
    assert!(app.enabled("analyse-position"));

    const LUCENA: &str = "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1";
    set_board(&mut app, "Lucena");
    wait_for_fen(&mut app, LUCENA);
    // The choice is not left showing once the board is set: it would name the board after edits.
    let shown = app.with_window(|window, _| {
        window
            .try_find_by_label("Set the board")
            .and_then(|select| select.value().map(str::to_string))
    });
    assert_eq!(shown.as_deref(), Some("Set the board"));
    assert_eq!(app.find(("editor-turn", 0usize)).selected(), Some(true));
    assert_eq!(app.find("castling-K").checked(), Some(false));
    // Edited, the same endgame is set up again from the start.
    app.click("remove-pieces-White");
    app.click_square("b7", true);
    wait_for_fen(&mut app, "1K1k4/8/8/8/8/8/r7/2R5 w - - 0 1");
    set_board(&mut app, "Lucena");
    wait_for_fen(&mut app, LUCENA);
}

/// ⌘Z takes back the editor's changes one by one, and ⇧⌘Z redoes them.
#[gpui_kit::test]
fn the_editor_undoes_and_redoes_its_changes(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    set_board(&mut app, "Empty board");
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 w - - 0 1");
    app.click(("editor-turn", 1usize));
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 b - - 0 1");
    app.press("secondary-z");
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 w - - 0 1");
    app.press("secondary-z");
    wait_for_fen(&mut app, START_FEN);
    // Nothing more to undo: the start stays.
    app.press("secondary-z");
    wait_for_fen(&mut app, START_FEN);
    app.press("shift-secondary-z");
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 w - - 0 1");
    // A new change drops what was undone.
    set_board(&mut app, "Starting position");
    wait_for_fen(&mut app, START_FEN);
    app.press("shift-secondary-z");
    wait_for_fen(&mut app, START_FEN);
    app.press("secondary-z");
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 w - - 0 1");
}

/// The editor sets up positions in the other variants: Horde's start, read by Horde's rules and
/// analysed as a Horde game; a pasted Crazyhouse FEN brings its variant and keeps its pockets.
#[gpui_kit::test]
fn the_editor_sets_up_a_variant_position(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    app.click_label("Choose a variant");
    // Horde is sixth after standard chess.
    for _ in 0..6 {
        app.press("down");
    }
    app.press("enter");
    set_board(&mut app, "Starting position");
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1",
    );
    // White has no king, which only Horde allows.
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
    app.click("analyse-position");
    app.wait_for("the Horde game on the analysis board", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.header("Variant") == "Horde"
                && page.shown_fen().starts_with("rnbqkbnr/pppppppp/8/1PP2PP1")
        })
    });

    app.open("Board editor");
    let crazyhouse = "rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 2 4";
    app.click_label("FEN");
    app.press("secondary-a");
    app.type_text(crazyhouse);
    app.press("enter");
    // The editor starts the move counters again, as for any position.
    wait_for_fen(
        &mut app,
        "rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 0 1",
    );
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
    let variant = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::editor::EditorPage>(cx)
            .map(|page| page.read(cx).game_setup())
    });
    assert_eq!(
        variant.expect("the editor").variant,
        kchess_domain::variant::Variant::Crazyhouse
    );
}

/// The spare pieces are buttons a screen reader names, chosen as the tools beside them are.
#[gpui_kit::test]
fn a_spare_piece_is_a_named_button_that_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    let queen = app.find("spare-White-Queen");
    assert_eq!(queen.role(), Some(gpui_kit::Role::Button));
    assert_eq!(queen.label(), Some("White queen"));
    assert_eq!(queen.selected(), Some(false));
    app.click("spare-White-Queen");
    app.wait_for("the queen to be chosen", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("spare-White-Queen")
            .is_some_and(|queen| queen.selected() == Some(true))
    });
    assert_eq!(app.find("spare-Black-Queen").selected(), Some(false));
}

#[gpui_kit::test]
fn an_empty_board_is_no_position_to_analyse(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    set_board(&mut app, "Empty board");
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 w - - 0 1");
    assert_eq!(app.status(), "Not a legal position yet");
    for action in ["analyse-position", "play-stockfish", "play-friend"] {
        assert!(!app.enabled(action), "{action} needs a legal position");
    }
    // Castling needs the king and rook at home.
    assert!(!app.enabled("castling-K"));

    set_board(&mut app, "Starting position");
    wait_for_fen(&mut app, START_FEN);
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
}

#[gpui_kit::test]
fn a_position_set_up_with_pieces_is_analysed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    set_board(&mut app, "Empty board");
    for (piece, squares) in [
        ("spare-White-King", &["g1"][..]),
        ("spare-White-Rook", &["a1"]),
        ("spare-Black-King", &["g8"]),
        ("spare-Black-Pawn", &["f7", "g7", "h7"]),
    ] {
        app.click(piece);
        for square in squares {
            app.click_square(square, true);
        }
    }
    wait_for_fen(&mut app, "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1");
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );

    app.click("analyse-position");
    app.find("analysis-more");
    app.click("analysis-more");
    app.click_label("Copy FEN");
    assert_eq!(
        clipboard(&mut app).as_deref(),
        Some("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1")
    );
}

#[gpui_kit::test]
fn the_bin_and_a_dragged_piece_remove_and_move_pieces(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    app.click("remove-pieces-White");
    app.click_square("a2", true);
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/8/8/1PPPPPPP/RNBQKBNR w KQkq - 0 1",
    );
    app.click("move-pieces-White");
    app.drag_square("e2", "e4", true);
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/4P3/8/1PPP1PPP/RNBQKBNR w KQkq - 0 1",
    );
}

#[gpui_kit::test]
fn the_side_to_move_and_castling_rights_show_in_the_fen(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    app.click(("editor-turn", 1usize));
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1",
    );
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
    app.click("castling-K");
    app.click("castling-q");
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b Qk - 0 1",
    );
}

/// A pasted Chess960 position keeps its castling; a king moved off e1 in a standard one loses
/// White's, rather than castling Chess960-style from d1.
#[gpui_kit::test]
fn chess960_castling_is_kept_and_a_moved_king_drops_its_own(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    app.drag_square("e1", "d1", true);
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBK1BNR w kq - 0 1",
    );
    // Castling from d1 is allowed in Chess960, and offered, but not ticked for you.
    assert!(app.enabled("castling-Q"));
    assert_eq!(app.find("castling-Q").checked(), Some(false));

    app.click_label("FEN");
    app.press("secondary-a");
    app.type_text("bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1");
    app.press("enter");
    wait_for_fen(
        &mut app,
        "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1",
    );
    for key in ["K", "Q", "k", "q"] {
        assert_eq!(
            app.find(format!("castling-{key}")).checked(),
            Some(true),
            "{key}"
        );
    }
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );
}

#[gpui_kit::test]
fn a_typed_fen_sets_the_board_and_one_that_is_not_legal_is_not_analysed(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = editor(cx);
    app.click_label("FEN");
    app.press("secondary-a");
    app.type_text("bad-fen");
    app.press("enter");
    // Nothing changed behind the refused text.
    assert!(
        !app.shows("status-banner"),
        "a legal position has no banner"
    );

    app.press("secondary-a");
    app.type_text("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1");
    app.press("enter");
    wait_for_fen(&mut app, "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1");
    assert_eq!(app.find(("editor-turn", 1usize)).selected(), Some(true));

    // Seventeen pieces to a side is more than Stockfish will take.
    app.press("secondary-a");
    app.type_text("rnbqkbnr/pppppppp/8/8/3q4/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    app.press("enter");
    wait_for_fen(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/3q4/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    );
    assert_eq!(app.status(), "Not a legal position yet");
    assert!(!app.enabled("analyse-position"));
}

#[gpui_kit::test]
fn the_position_can_be_played_over_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    app.click_label("FEN");
    app.press("secondary-a");
    app.type_text("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1");
    app.press("enter");
    wait_for_fen(&mut app, "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1");
    app.click("play-friend");
    app.find("local-new");
    // 2026-11-20, Windows CI: the move was typed before the page had read its saved game, while
    // the move box takes nothing, so it was lost. The position starts once that read is in.
    super::local::wait_resumed(&mut app);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Kd2");
    app.press("enter");
    app.wait_for_moves(&["Kd2"]);
}

/// Export `label` from the analysis board's Export menu into a file; its bytes.
fn export(app: &mut Harness, label: &str, file: &str) -> Vec<u8> {
    app.click("analysis-export");
    app.click_label(label);
    app.wait_for_save_dialog();
    let folder = tempfile::tempdir().expect("a folder to save in");
    let path = folder.path().join(file);
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    app.wait_for("Export to take clicks again", |window, _| {
        window
            .try_find("analysis-export")
            .is_some_and(|button| button.disabled() != Some(true))
    });
    std::fs::read(&path).expect("the saved file")
}

#[gpui_kit::test]
fn a_pgn_file_keeps_the_variations_comments_and_headers(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(
        &mut app,
        "[Date \"2001.02.03\"] 1. e4 e5 { The usual reply } (1... c5) 2. Nf3 *",
    );
    app.find("tree-e2e4 c7c5");
    let pgn = String::from_utf8(export(&mut app, "PGN file", "game.pgn")).expect("text");
    assert!(pgn.contains("[Date \"2001.02.03\"]"), "{pgn}");
    assert!(pgn.contains("The usual reply"), "{pgn}");
    assert!(pgn.contains("( 1... c5 )"), "{pgn}");
}

#[gpui_kit::test]
fn a_png_shows_the_position_in_the_variation_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 (1... c5) *");
    app.click("tree-e2e4 c7c5");
    let in_variation = export(&mut app, "PNG of this position", "variation.png");
    // The same position, now on the main line.
    app.click("analysis-more");
    app.click_label("Make main line");
    app.click("tree-e2e4 c7c5");
    let on_main_line = export(&mut app, "PNG of this position", "main.png");
    assert!(in_variation == on_main_line, "the PNG shows 1... c5");
}

/// A Lichess game link pasted into the import fetches that game, opened from the side and at the
/// move the link names.
#[gpui_kit::test]
fn a_lichess_game_link_imports_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(
        &mut app,
        &format!(
            "https://lichess.org/{}/black#3",
            super::fake_lichess::LINKED_GAME
        ),
    );
    app.wait_gone("import-run");
    app.find("tree-e2e4 e7e5 g1f3 b8c6 f1b5 a7a6");
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
}

/// A slow link's game arriving after the import was cancelled does not replace the board.
#[gpui_kit::test]
fn a_cancelled_link_import_leaves_the_board_alone(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::{HELD_GAME, HELD_GAME_ASKED, HELD_GAME_RELEASED};
    use std::sync::atomic::Ordering;
    let mut app = analysis(cx);
    app.online();
    import(&mut app, "1. d4 d5 *");
    app.find("tree-d2d4 d7d5");
    app.click("analysis-import");
    app.fill_in_dialog(
        "FEN, PGN or Lichess link",
        &format!("https://lichess.org/{HELD_GAME}"),
    );
    app.click("import-run");
    app.wait_for("the export to be asked for", |_, _| {
        HELD_GAME_ASKED.load(Ordering::SeqCst)
    });
    app.click("import-cancel");
    app.settle();
    HELD_GAME_RELEASED.store(true, Ordering::SeqCst);
    app.settle();
    app.settle();
    app.find("tree-d2d4 d7d5");
    assert!(!app.shows("tree-e2e4"), "the late game replaced the board");
}

/// The board's last search's client id, and whether the engine is searching.
pub(super) fn engine_search(app: &mut Harness) -> (Option<u64>, bool) {
    app.with_window(|_, cx| {
        let page = crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board");
        page.read(cx).engine_search()
    })
}

/// Send `stopAnalysis` naming `client`'s search, and wait for the core's answer.
pub(super) fn stop_search(app: &mut Harness, client: Option<u64>, kill: bool) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let answered = Arc::new(AtomicBool::new(false));
    let stop = app.cx.update(|cx| {
        cx.global::<crate::core::AppCore>()
            .request(kchess_contracts::calls::StopAnalysis {
                kill: kill.then_some(true),
                client: client.map(kchess_contracts::check::Bounded),
            })
    });
    let done = Arc::clone(&answered);
    app.cx
        .background_executor
        .spawn(async move {
            stop.await.expect("the stop is answered");
            done.store(true, Ordering::SeqCst);
        })
        .detach();
    app.wait_for("the stop's answer", |_, _| answered.load(Ordering::SeqCst));
}

/// The board stops its search and starts the next as you step. The core runs calls in any order,
/// and a stop that ran after the next start aborted it: the engine line read "This operation was
/// aborted" and the engine stayed quiet until the next move. The stop for the earlier search, run
/// late (kill and all), now leaves the board searching.
#[gpui_kit::test]
fn a_stop_that_lands_after_the_next_search_leaves_the_engine_searching(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = Harness::start(cx);
    // An infinite search runs until stopped, so a stop that ends it shows.
    app.cx.update(|cx| {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::AnalysisInfinite(Some(true)),
        )
    });
    app.open("Analysis board");
    app.find("chess-board");
    wait_for_search(&mut app);
    let (first, busy) = engine_search(&mut app);
    assert!(first.is_some() && busy, "the board searches the start");

    import(&mut app, "1. e4");
    app.wait_for("the search of the next position", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            let (client, busy) = page.engine_search();
            client != first && busy && page.engine_text(cx).starts_with("Depth ")
        })
    });
    let (next, _) = engine_search(&mut app);

    stop_search(&mut app, first, true);
    app.settle();
    let (client, busy) = engine_search(&mut app);
    assert_eq!(client, next);
    assert!(busy, "the late stop ended the board's search");
    let text = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board")
            .read(cx)
            .engine_text(cx)
    });
    assert!(text.starts_with("Depth "), "{text}");

    // Its own stop ends it, so the check above can fail.
    stop_search(&mut app, next, false);
    app.wait_for("the board's search to end", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| !page.read(cx).engine_search().1)
    });
}

/// 2026-11-20: a restarted shared core numbers its searches' updates from 1 again, and the
/// board kept the highest number the previous core had sent, so it dropped every update of the
/// new core's searches and its engine showed nothing until their numbers caught up. The board
/// searches as every board does (`PositionEngine`), which counts each search's updates afresh.
#[gpui_kit::test]
fn the_engine_follows_a_restarted_core_from_its_first_update(cx: &mut gpui_kit::TestAppContext) {
    use crate::core::{AppCore, ClientEvent, CoreEvent};
    use kchess_contracts::types::{AnalysisUpdate, EngineLine};
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    app.find("chess-board");
    wait_for_search(&mut app);
    // More searches, so the previous core's numbers are past the new core's first.
    import(&mut app, "1. e4 e5");
    wait_for_search(&mut app);
    let send = |app: &mut Harness, event: ClientEvent| {
        app.cx.update(|cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(event));
        });
    };
    let page = |app: &mut Harness| {
        app.with_window(|_, cx| {
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
                .expect("the analysis board")
        })
    };
    // Taken before reconnecting: `with_window` runs the app until it is idle, which would let the
    // new search's own updates in first (higher numbers from the same core, which rightly win).
    let board = page(&mut app);
    send(&mut app, ClientEvent::Reconnected);
    // The new core's first update for the board's new search, before the test lets anything else
    // arrive: a depth no real search here reaches.
    let (client, fen, context) = app.cx.update(|cx| {
        let board = board.read(cx);
        let (client, _) = board.engine_search();
        let (fen, context) = board.engine_target();
        (client, fen, context)
    });
    let client = client.and_then(|client| i64::try_from(client).ok());
    assert!(
        client.is_some(),
        "the board searches again for the new core"
    );
    send(
        &mut app,
        ClientEvent::Event(CoreEvent::Analysis(AnalysisUpdate {
            id: 1,
            fen,
            depth: 77.,
            nps: None,
            lines: vec![EngineLine {
                rank: 1,
                depth: 77.,
                cp: Some(20.),
                mate: None,
                pv: vec!["g1f3".into()],
            }],
            done: false,
            context,
            client_id: client,
            reason: None,
            engine: "Stockfish".into(),
            error: None,
        })),
    );
    let text = app.cx.update(|cx| board.read(cx).engine_text(cx));
    assert!(text.starts_with("Depth 77"), "{text}");
}

/// The FEN of the position the analysis board shows.
fn shown_fen(app: &mut Harness) -> String {
    app.with_window(|_, cx| {
        let page = crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board");
        page.read(cx).shown_fen()
    })
}

/// Wait until the engine searches the position shown: a request standard rules refuse (one
/// sent without its variant) shows an error instead.
fn wait_for_search(app: &mut Harness) {
    app.wait_for("the engine to search", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).engine_text(cx).starts_with("Depth "))
    });
}

/// An Atomic game is played by Atomic's rules: its capture explodes, which standard chess would
/// not show. A variant KChess does not play is refused.
#[gpui_kit::test]
fn a_variant_game_is_played_by_its_own_rules(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "[Variant \"Bughouse\"]\n\n1. e4 d5 2. exd5 *");
    assert!(app.shows("import-run"), "the dialog stays");
    assert!(!app.shows("tree-e2e4"));
    app.fill_in_dialog(
        "FEN, PGN or Lichess link",
        "[Variant \"Atomic\"]\n\n1. e4 d5 2. exd5 *",
    );
    app.click("import-run");
    app.wait_gone("import-run");
    app.click("tree-e2e4 d7d5 e4d5");
    // The capturing pawn exploded with the one it took.
    assert_eq!(
        shown_fen(&mut app),
        "rnbqkbnr/ppp1pppp/8/8/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2"
    );
    // Fairy-Stockfish reviews the game; Lichess's database holds Atomic games too.
    assert!(app.shows("Review"));
    assert!(app.shows("Explorer"));
    wait_for_search(&mut app);
}

/// A Crazyhouse game shows its pockets by the board; a drop from one is played and analysed.
#[gpui_kit::test]
fn a_crazyhouse_drop_is_played_from_the_pocket(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(
        &mut app,
        "[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 *",
    );
    app.wait_gone("import-run");
    app.click("tree-e2e4 d7d5 e4d5 d8d5");
    app.find("pocket-White-Pawn");
    app.find("pocket-Black-Pawn");
    app.click("pocket-White-Pawn");
    app.click_square("e3", true);
    app.find("tree-e2e4 d7d5 e4d5 d8d5 P@e3");
    assert_eq!(selected(&mut app, "e2e4 d7d5 e4d5 d8d5 P@e3"), Some(true));
    // The drop's position goes to the engine by Crazyhouse's rules, which standard rules refuse.
    wait_for_search(&mut app);
    // The game keeps its variant in its PGN.
    app.click("analysis-more");
    app.wait_for("the menu", |window, _| {
        window.try_find_by_label("Copy PGN").is_some()
    });
    app.click_label("Copy PGN");
    let pgn = clipboard(&mut app).expect("a copied PGN");
    assert!(pgn.contains("[Variant \"Crazyhouse\"]"), "{pgn}");
    assert!(pgn.contains("3. P@e3"), "{pgn}");
    // The computer plays on from the drop, in Crazyhouse, as White; the player takes Black.
    app.click("analysis-more");
    app.wait_for("the menu", |window, _| {
        window
            .try_find_by_label("Play Stockfish from here")
            .is_some()
    });
    app.click_label("Play Stockfish from here");
    app.wait_for("a Crazyhouse game from the drop", |_, cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.setup_variant() == kchess_domain::variant::Variant::Crazyhouse
                && page
                    .setup_fen()
                    .starts_with("rnb1kbnr/ppp1pppp/8/3q4/8/4P3/PPPP1PPP/")
        })
    });
    // The board editor takes the position in Crazyhouse, pockets and all.
    app.open("Analysis board");
    app.click("analysis-more");
    app.wait_for("the menu", |window, _| {
        window.try_find_by_label("Edit this position").is_some()
    });
    app.click_label("Edit this position");
    wait_for_fen(
        &mut app,
        "rnb1kbnr/ppp1pppp/8/3q4/8/4P3/PPPP1PPP/RNBQKBNR[p] b KQkq - 0 1",
    );
}

/// The explorer looks a variant's position up in Lichess's games of that variant, offers only the
/// databases that hold them, and plays a drop it lists.
#[gpui_kit::test]
fn the_explorer_looks_up_a_crazyhouse_position_in_its_variant(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open("Analysis board");
    app.find("chess-board");
    import(
        &mut app,
        "[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 *",
    );
    app.wait_gone("import-run");
    app.click("tree-e2e4 d7d5 e4d5 d8d5");
    app.click("Explorer");
    app.click("explorer-lookup");
    app.wait_for("the Crazyhouse continuation", |window, _| {
        window.try_find_by_label("Play P@e3").is_some()
    });
    assert!(app.with_window(|window, _| window.try_find_by_label("Masters").is_none()));
    app.click_label("Play P@e3");
    app.click("Moves");
    assert_eq!(selected(&mut app, "e2e4 d7d5 e4d5 d8d5 P@e3"), Some(true));

    // Chess960 is standard chess from another start: the masters' games and the tablebase
    // still answer it.
    import(
        &mut app,
        "[Variant \"Chess960\"]\n[FEN \"bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1\"]\n\n1. e4 *",
    );
    app.wait_gone("import-run");
    app.click("tree-e2e4");
    app.click("Explorer");
    app.wait_for("every database", |window, _| {
        window.try_find_by_label("Masters").is_some()
            && window.try_find_by_label("Tablebase").is_some()
    });
}

/// An Antichess ending is looked up in Lichess's Antichess tablebase, whose move plays on the
/// board.
#[gpui_kit::test]
fn the_explorer_looks_up_an_antichess_ending_in_its_tablebase(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open("Analysis board");
    app.find("chess-board");
    import(
        &mut app,
        "[Variant \"Antichess\"]\n[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/R7/6k1 w - - 0 1\"]\n\n1. Ra1 Kh1 *",
    );
    app.wait_gone("import-run");
    app.click("tree-a2a1 g1h1");
    app.click("Explorer");
    app.click_label("Tablebase");
    app.click("explorer-lookup");
    app.wait_for("the Antichess tablebase's move", |window, _| {
        window.try_find_by_label("Play Rxh1#").is_some()
    });
    assert!(app.with_window(|window, _| window.try_find_by_label("Masters").is_none()));
    app.click_label("Play Rxh1#");
    app.click("Moves");
    assert_eq!(selected(&mut app, "a2a1 g1h1 a1h1"), Some(true));
}

const TATA_STEEL: &str = r#"[Event "Tata Steel"]
[Date "2024.01.20"]
[White "Carlsen, Magnus"]
[Black "Gukesh D"]
[Result "1-0"]
[WhiteElo "2830"]
[BlackElo "2725"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 1-0

[Event "Tata Steel"]
[Date "2024.01.21"]
[White "Gukesh D"]
[Black "Carlsen, Magnus"]
[Result "1/2-1/2"]
[WhiteElo "2725"]
[BlackElo "2830"]

1. Nf3 Nc6 2. e4 e5 3. d4 exd4 1/2-1/2

[Event "Club"]
[White "Smith"]
[Black "Jones"]
[Result "0-1"]

1. d4 d5 2. c4 0-1
"#;

/// With no game database yet, the explorer's Database tab imports a PGN file, then looks the
/// position up in it: the moves its games played, those of one player with one side, and a
/// listed game opened on the board.
#[gpui_kit::test]
fn the_explorer_imports_a_game_database_and_looks_positions_up_in_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = analysis(cx);
    app.click("Explorer");
    app.click_label("Database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("tata.pgn");
    std::fs::write(&path, TATA_STEEL).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    let shows =
        |window: &mut gpui_kit::Window, label: &str| window.try_find_by_label(label).is_some();
    app.wait_for("every game's first move", |window, _| {
        ["Play e4", "Play Nf3", "Play d4"]
            .iter()
            .all(|label| shows(window, label))
    });
    assert!(!app.shows("gamedb-import"), "the import is done");

    // Carlsen's games, then only those he had Black in.
    app.click_label("Player name");
    app.type_text("carlsen");
    app.wait_for("Carlsen's moves", |window, _| {
        shows(window, "Play e4") && !shows(window, "Play d4")
    });
    app.click_label("as Black");
    app.wait_for("Carlsen's moves with Black", |window, _| {
        shows(window, "Play Nf3") && !shows(window, "Play e4")
    });
    // Its one game, listed under the moves, opens on the board.
    app.click(("explorer-game", 0usize));
    app.click("Moves");
    app.find("tree-g1f3 b8c6 e2e4 e7e5");
}

/// An import's progress shows in the explorer's Database tab as the core reports it, with a
/// database already there. Like the Database page, the explorer drew the import card again only
/// when the list of databases changed, so its count stopped at the first one.
#[gpui_kit::test]
fn the_explorers_import_progress_follows_the_core(cx: &mut gpui_kit::TestAppContext) {
    use super::database::{report_import, wait_for_progress};
    use kchess_contracts::types::GameDbPhase;
    let mut app = analysis(cx);
    app.click("Explorer");
    app.click_label("Database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("tata.pgn");
    std::fs::write(&path, TATA_STEEL).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    app.wait_for("the database looked up", |window, _| {
        window.try_find_by_label("Play e4").is_some()
    });

    report_import(&mut app, GameDbPhase::Reading, 0);
    wait_for_progress(&mut app, "Importing · 0 games");
    report_import(&mut app, GameDbPhase::Reading, 85_000);
    wait_for_progress(&mut app, "Importing · 85,000 games");
    report_import(&mut app, GameDbPhase::Indexing, 240_000);
    wait_for_progress(&mut app, "Building the opening tree · 240,000 games");
    report_import(&mut app, GameDbPhase::Cancelled, 0);
    app.wait_for("the import card gone", |window, _| {
        window.try_find("gamedb-status").is_none()
    });
}

/// A public Lichess study's link imports the chapter it names, or the study's first, in its own
/// variant.
#[gpui_kit::test]
fn a_lichess_study_link_imports_its_chapter(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::{STUDY, STUDY_CHAPTER, VARIANT_STUDY};
    let mut app = analysis(cx);
    import(
        &mut app,
        &format!("https://lichess.org/study/{STUDY}/{STUDY_CHAPTER}"),
    );
    app.wait_gone("import-run");
    app.find("tree-d2d4 d7d5 c2c4 e7e6");

    import(&mut app, &format!("lichess.org/study/{VARIANT_STUDY}"));
    app.wait_gone("import-run");
    app.find("tree-e2e4 d7d5 e4d5 d8d5");
    app.find("pocket-White-Pawn");
}

/// Quick Pick runs the editor's buttons: the board is cleared from it, and the actions an
/// unplayable position cannot take are left out until it is playable again.
#[gpui_kit::test]
fn the_editors_actions_are_in_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = editor(cx);
    let run = |app: &mut Harness, label: &str| {
        app.press("secondary-k");
        app.type_text(&format!(">{label}"));
        super::palette::wait_for_first(app, label);
        app.press("enter");
        app.settle();
    };
    run(&mut app, "Clear board");
    wait_for_fen(&mut app, "8/8/8/8/8/8/8/8 w - - 0 1");
    // No kings: nothing can be played or analysed from here.
    app.press("secondary-k");
    app.type_text(">Analyse this position");
    app.settle();
    let listed: Vec<String> = app.with_window(|window, _| {
        (0..10usize)
            .filter_map(|index| window.try_find(("palette-item", index)))
            .filter_map(|item| item.label().map(str::to_string))
            .collect()
    });
    assert!(
        !listed.iter().any(|label| label == "Analyse this position"),
        "{listed:?}"
    );
    app.press("escape");
    app.settle();
    run(&mut app, "Starting position");
    wait_for_fen(&mut app, START_FEN);
}

/// Drop `name` holding `text` on the window, and let it open.
fn drop_file(app: &mut Harness, name: &str, text: &str) -> tempfile::TempDir {
    let folder = app.drop_file(name, text.as_bytes());
    app.settle();
    folder
}

/// A PGN file dropped on the window opens on the analysis board, from any page; over unsaved
/// analysis it asks first.
#[gpui_kit::test]
fn a_dropped_pgn_file_opens_on_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let _file = drop_file(&mut app, "game.pgn", "1. e4 e5 2. Nf3 *");
    app.find("tree-e2e4 e7e5 g1f3");
    assert_eq!(
        app.cx.update(|cx| crate::shell::current_page(cx)),
        Some(crate::pages::Page::Analysis)
    );
    assert!(!app.shows("import-run"));
    // The board now holds unsaved moves: another file asks before replacing them.
    let _file = drop_file(&mut app, "other.PGN", "1. d4 d5 *");
    app.click("ok");
    app.settle();
    app.find("tree-d2d4 d7d5");
    assert!(!app.shows("tree-e2e4"));
    assert!(!app.shows("import-run"));
}

/// A dropped FEN opens that position; a file the import cannot read keeps the dialog open with
/// the reason, and a file that is not a game is refused.
#[gpui_kit::test]
fn a_dropped_file_that_is_no_game_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    let fen = "8/8/8/4k3/8/8/4P3/4K3 w - - 0 1";
    let _file = drop_file(&mut app, "ending.fen", fen);
    // A dropped file waits for the board's saved session to be read.
    app.wait_for("the dropped position", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).shown_fen() == fen)
    });
    let _file = drop_file(&mut app, "notes.txt", "not a game");
    app.find("import-error");
    app.click("import-cancel");
    app.settle();
    let _file = drop_file(&mut app, "board.png", "png");
    assert!(!app.shows("import-run"));
    // A PGN over the import's 2 MB is refused before it is read, from any page.
    app.open("Puzzles");
    let big = format!("1. e4 e5 *{}", " ".repeat(2 * 1024 * 1024));
    let _file = drop_file(&mut app, "huge.pgn", &big);
    assert!(!app.shows("import-run"));
    assert_eq!(
        app.cx.update(|cx| crate::shell::current_page(cx)),
        Some(crate::pages::Page::Puzzles)
    );
}

/// The export's picture of `fen` with cburnett pieces on the brown board, from `orientation`'s
/// side: a picture of a board as a website shows one.
fn board_picture(fen: &str, orientation: shakmaty::Color) -> Vec<u8> {
    let options = kchess_ui_board::game_image::ImageOptions {
        setup: kchess_domain::variant::Setup::standard_at(fen),
        moves: Vec::new(),
        orientation,
        board_theme: "brown".into(),
        piece_set: "cburnett".into(),
        white: String::new(),
        black: String::new(),
        size: 400,
    };
    kchess_ui_board::game_image::position_png(&options, 0).expect("the picture")
}

/// A dropped or pasted picture of a board sets its position up in the board editor, facing as
/// the picture did, from any page; a picture with no board leaves the page as it was.
#[gpui_kit::test]
fn a_picture_of_a_board_is_set_up_in_the_editor(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let italian = "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4";
    let png = board_picture(italian, shakmaty::Color::Black);
    let _file = app.drop_file("board.png", &png);
    app.wait_for_page(crate::pages::Page::Editor);
    // The editor starts the move counters again, as for any position.
    wait_for_fen(
        &mut app,
        "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 0 1",
    );
    let marked = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::editor::EditorPage>(cx)
            .map(|page| page.read(cx).marked().to_vec())
    });
    assert_eq!(
        marked,
        Some(Vec::new()),
        "a clean picture leaves nothing to check"
    );
    assert!(!app.shows("editor-marked"));
    // The board faces as the picture did: Black at the bottom.
    app.click("spare-White-Queen");
    app.click_square("a3", false);
    wait_for_fen(
        &mut app,
        "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/Q7/PPPP1PPP/RNB1K1NR w KQkq - 0 1",
    );

    app.open("Puzzles");
    let ending = "8/5k2/8/3K4/8/8/4P3/8 w - - 0 1";
    let png = board_picture(ending, shakmaty::Color::White);
    app.cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_image(
            &gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, png),
        ));
    app.press("secondary-v");
    app.wait_for_page(crate::pages::Page::Editor);
    wait_for_fen(&mut app, ending);

    // Pasted in Quick Pick's field, which holds no picture, it opens the same way.
    app.open("Puzzles");
    app.press("secondary-k");
    app.press("secondary-v");
    app.wait_for_page(crate::pages::Page::Editor);
    wait_for_fen(&mut app, ending);

    // The app's icon: a rook, but no board.
    app.open("Puzzles");
    let icon = include_bytes!("../../assets/icon.png");
    use gpui_kit::component::WindowExt as _;
    let notices = app.with_window(|window, cx| window.notifications(cx).len());
    let _file = app.drop_file("icon.png", icon);
    app.wait_for("the notice that no board was found", |window, cx| {
        window.notifications(cx).len() > notices
    });
    assert_eq!(
        app.cx.update(|cx| crate::shell::current_page(cx)),
        Some(crate::pages::Page::Puzzles)
    );
}

/// The squares a picture was read with little certainty are ringed with one line saying so,
/// until a piece is put on each or the board is set up again.
#[gpui_kit::test]
fn the_squares_to_check_are_marked_until_changed(cx: &mut gpui_kit::TestAppContext) {
    use shakmaty::Square;
    let mut app = editor(cx);
    let marked = |app: &mut Harness| {
        app.cx.update(|cx| {
            crate::shell::view::<crate::pages::editor::EditorPage>(cx)
                .map(|page| page.read(cx).marked().to_vec())
                .unwrap_or_default()
        })
    };
    app.with_window(|window, cx| {
        if let Some(editor) = crate::shell::view::<crate::pages::editor::EditorPage>(cx) {
            editor.update(cx, |editor, cx| {
                editor.set_picture_position(
                    "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1",
                    shakmaty::Color::White,
                    vec![Square::E4, Square::A3],
                    window,
                    cx,
                )
            });
        }
    });
    wait_for_fen(&mut app, "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1");
    assert!(app.shows("editor-marked"));
    // A piece put on a marked square has been checked.
    app.click("spare-White-Queen");
    app.click_square("a3", true);
    wait_for_fen(&mut app, "4k3/8/8/8/4P3/Q7/8/4K3 w - - 0 1");
    assert_eq!(marked(&mut app), [Square::E4]);
    set_board(&mut app, "Starting position");
    wait_for_fen(&mut app, START_FEN);
    assert!(marked(&mut app).is_empty());
    assert!(!app.shows("editor-marked"));
}

/// A picture read from White's side that was drawn from Black's: one click puts every piece on
/// the opposite square and turns the board, the rings moving with their pieces, and back again.
/// Another position set up is no picture's, so the choice goes.
#[gpui_kit::test]
fn a_picture_read_from_the_wrong_side_is_turned_around(cx: &mut gpui_kit::TestAppContext) {
    use shakmaty::Square;
    let mut app = editor(cx);
    let page = |app: &mut Harness| {
        app.cx.update(|cx| {
            crate::shell::view::<crate::pages::editor::EditorPage>(cx)
                .map(|page| page.read(cx).marked().to_vec())
                .unwrap_or_default()
        })
    };
    assert!(!app.shows("editor-turn-around"));
    app.with_window(|window, cx| {
        if let Some(editor) = crate::shell::view::<crate::pages::editor::EditorPage>(cx) {
            editor.update(cx, |editor, cx| {
                editor.set_picture_position(
                    "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1",
                    shakmaty::Color::White,
                    vec![Square::B2],
                    window,
                    cx,
                )
            });
        }
    });
    wait_for_fen(&mut app, "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1");
    assert_eq!(
        app.find("editor-turn-around").label(),
        Some("Picture was from Black's side")
    );
    app.click("editor-turn-around");
    wait_for_fen(&mut app, "R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
    assert_eq!(page(&mut app), [Square::G7]);
    assert_eq!(
        app.find("editor-turn-around").label(),
        Some("Picture was from White's side")
    );
    app.click("editor-turn-around");
    wait_for_fen(&mut app, "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1");
    assert_eq!(page(&mut app), [Square::B2]);
    set_board(&mut app, "Starting position");
    wait_for_fen(&mut app, START_FEN);
    assert!(!app.shows("editor-turn-around"));
}

/// The import's Open file… reads a PGN file from disk, as if it were pasted.
#[gpui_kit::test]
fn the_import_opens_a_pgn_file(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("game.pgn");
    std::fs::write(&path, "1. c4 e5 *").expect("the file");
    app.click("analysis-import");
    app.click("import-file");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    app.settle();
    app.find("tree-c2c4 e7e5");
    assert!(!app.shows("import-run"));
}

/// A file dragged over the window shows where it will go, and only a file from outside the app:
/// the zone is hidden before the drag, while it is over the window, and after it leaves.
#[gpui_kit::test]
fn a_dragged_file_shows_where_it_will_open(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::InputEvent as _;
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    assert!(!app.shows("drop-zone"));
    let position = app.with_window(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.6, size.height * 0.5)
    });
    let paths = gpui_kit::ExternalPaths(std::iter::once("game.pgn".into()).collect());
    app.with_window(|window, cx| {
        window.dispatch_event(
            gpui_kit::FileDropEvent::Entered { position, paths }.to_platform_input(),
            cx,
        );
        window.dispatch_event(
            gpui_kit::FileDropEvent::Pending { position }.to_platform_input(),
            cx,
        );
    });
    app.settle();
    assert!(app.shows("drop-zone"));
    app.with_window(|window, cx| {
        window.dispatch_event(gpui_kit::FileDropEvent::Exited.to_platform_input(), cx)
    });
    app.settle();
    assert!(!app.shows("drop-zone"));
}

/// X shows the opponent's threat, as on Lichess: the engine searches the position with the other
/// side to move, Space does not play the threat's move, and X again goes back. In check there is
/// no threat to show.
#[gpui_kit::test]
fn x_shows_the_threat(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    let page = |app: &mut Harness| {
        app.cx.update(|cx| {
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
                .expect("the analysis board")
        })
    };
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.find("tree-e2e4");
    wait_for_search(&mut app);
    app.click("chess-board");
    app.press("x");
    let analysis = page(&mut app);
    let threat = app
        .cx
        .update(|cx| analysis.read(cx).threat_shown())
        .expect("a threat to search");
    // White to move again, en passant forgotten.
    assert_eq!(
        threat,
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1"
    );
    app.wait_for("the threat to be searched", |_, cx| {
        analysis
            .read(cx)
            .engine_text(cx)
            .starts_with("Threat · Depth ")
    });
    // Space plays the best move of the position shown, never the threat's.
    app.press("space");
    app.settle();
    assert!(!app.shows("tree-e2e4 e7e5"));
    assert_eq!(
        app.cx.update(|cx| analysis.read(cx).shown_fen()),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    );
    app.press("x");
    assert_eq!(app.cx.update(|cx| analysis.read(cx).threat_shown()), None);
    wait_for_search(&mut app);

    // In check the side to move cannot pass: no threat, the ordinary search.
    import(
        &mut app,
        "rnbqkbnr/ppppp1pp/8/5p1Q/4P3/8/PPPP1PPP/RNB1KBNR b KQkq - 1 2",
    );
    app.click("chess-board");
    app.press("x");
    assert_eq!(app.cx.update(|cx| analysis.read(cx).threat_shown()), None);
    wait_for_search(&mut app);
}

/// Copy line copies the moves to the one shown, without the side lines or what follows.
#[gpui_kit::test]
fn the_line_to_a_move_is_copied(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 *");
    app.click("tree-e2e4 e7e5 g1f3");
    app.click("analysis-more");
    app.click_label("Copy line");
    let copied = app
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(copied.contains("1. e4 e5 2. Nf3 *"), "{copied}");
    assert!(
        !copied.contains("c5") && !copied.contains("Nc6"),
        "{copied}"
    );

    // Quick Pick copies the line to the move shown, as the menu does.
    app.click("tree-e2e4 e7e5");
    app.press("secondary-k");
    app.type_text("Copy line");
    super::palette::wait_for_first(&mut app, "Copy line");
    app.press("enter");
    super::palette::wait_until_closed(&mut app);
    let copied = app
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(copied.contains("1. e4 e5 *"), "{copied}");
}

/// A step through the moves slides its piece, but not with Reduce motion on, and not while the
/// last step's slide is still under way (an arrow key held): that position stands at once. Slides
/// are timed by the test's clock, so each holds still until the clock moves past it.
#[gpui_kit::test]
fn pieces_slide_only_when_there_is_time_to(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 d6 *");
    app.click("tree-e2e4 e7e5 g1f3 d7d6");
    let slide = ("board-slide", 0usize);
    let settle = |app: &mut Harness| {
        app.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(1));
        app.cx.run_until_parked();
    };
    settle(&mut app);
    // The harness runs with Reduce motion on.
    app.press("left");
    assert_eq!(selected(&mut app, "e2e4 e7e5 g1f3"), Some(true));
    assert!(!app.shows(slide), "Reduce motion stills the piece");

    app.cx.update(|cx| cx.set_reduce_motion(false));
    settle(&mut app);
    app.press("left");
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
    assert!(app.shows(slide), "the knight slides back");
    // The next step comes before that slide ends: it stands at once.
    app.press("left");
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    assert!(!app.shows(slide), "a step during a slide stands at once");
    settle(&mut app);
    app.press("right");
    assert!(
        app.shows(slide),
        "a step after the slide ended slides again"
    );
}

/// A click picks a piece up and shows where it can go; a second click on it puts it down again,
/// as on Lichess. A still second click kept it selected, since only a moved pointer counted.
#[gpui_kit::test]
fn a_second_click_on_a_piece_puts_it_down(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    let e2 = ("square", usize::from(shakmaty::Square::E2));
    app.click_square("e2", true);
    assert_eq!(app.find(e2).selected(), Some(true));
    assert_eq!(app.square_name("e4"), "e4, empty, legal move");
    app.click_square("e2", true);
    assert_eq!(app.find(e2).selected(), Some(false));
    app.click_square("e2", true);
    assert_eq!(app.find(e2).selected(), Some(true));
}

/// How the profile holds the analysis board's session: `"blob"` for the unreadable one this test
/// writes, `"text"` once the app saves one.
fn stored_session(app: &Harness) -> rusqlite::Connection {
    let profile = app.profile.as_ref().expect("the profile").path();
    let db = rusqlite::Connection::open(profile.join("kchess.db")).expect("the profile's database");
    db.busy_timeout(super::TIMEOUT).expect("a busy timeout");
    db
}

fn session_type(db: &rusqlite::Connection) -> String {
    db.query_row(
        "SELECT typeof(body) FROM documents WHERE key = 'session:analysis'",
        [],
        |row| row.get(0),
    )
    .expect("the session is stored")
}

/// A session the profile holds but the core cannot read is not an empty board: the page says
/// so, and its moves are not saved over that session, which the analysis board once did after
/// taking the failed read for no session at all. A new board is the player's own and is saved.
#[gpui_kit::test]
fn a_session_that_cannot_be_read_is_not_saved_over(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let db = stored_session(&app);
    // Bytes where the core keeps text: its read of the session fails.
    db.execute(
        "INSERT INTO documents (key, body, updatedAt) VALUES ('session:analysis', X'7B7D', 0)
         ON CONFLICT(key) DO UPDATE SET body = excluded.body",
        [],
    )
    .expect("the unreadable session is written");
    app.open("Analysis board");
    app.wait_for("the failed read to show", |window, _| {
        window
            .try_find(("analysis-problem", 0usize))
            .and_then(|problem| problem.label().map(str::to_string))
            .is_some_and(|label| label.starts_with("Your unfinished game could not be read"))
    });
    app.click_square("e2", true);
    app.click_square("e4", true);
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    // Past the delay a save waits for more changes, then past every write sent.
    for _ in 0..(crate::game::session::SAVE_DELAY.as_millis() / 5 * 2) {
        app.tick();
    }
    let flushed = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = flushed.clone();
    app.cx.update(|cx| {
        let writes = cx
            .global::<crate::played::PlayedHandle>()
            .0
            .read(cx)
            .flushed();
        cx.spawn(async move |_| {
            let _ = writes.await;
            done.set(true);
        })
        .detach();
    });
    app.wait_for("the writes to be done", |_, _| flushed.get());
    assert_eq!(session_type(&db), "blob", "the session was saved over");

    app.press("secondary-n");
    app.click_label("Replace");
    app.wait_gone("tree-e2e4");
    app.wait_for("the new board to be saved", |_, _| {
        session_type(&db) == "text"
    });
    assert!(!app.shows(("analysis-problem", 0usize)));
}

/// The board's side as drawn.
fn board_side(app: &mut Harness) -> f32 {
    f32::from(app.find("chess-board").bounds().size.width)
}

/// Dragging the board's corner handle sizes the board, and nothing else: the piece under it stays.
/// Every board page draws the board at the size kept; a double click makes it as large as fits again, keeping nothing. A board page
/// sizes its board from the window alone, so a size the page did not read would leave the
/// other pages' boards as they were.
#[gpui_kit::test]
fn the_board_is_as_large_as_its_handle_leaves_it(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    // A queen on h1, under the handle, whose diagonal the drag follows: pressing the handle
    // reached the board under it too, which picked her up and played the drag as her move.
    import(&mut app, "4k3/8/8/8/8/8/8/4K2Q w - - 0 1");
    assert_eq!(app.square_name("h1"), "h1, white queen");
    let fit = board_side(&mut app);
    let handle = app.find("board-resize").bounds().center();
    let to = handle - gpui_kit::point(gpui_kit::px(120.), gpui_kit::px(120.));
    app.with_window(|window, cx| window.drag(handle, to, cx));
    app.settle();
    let h1 = ("square", usize::from(shakmaty::Square::H1));
    assert_eq!(
        app.find(h1).selected(),
        Some(false),
        "the queen is not picked up"
    );
    assert!(app.moves().is_empty(), "the queen stays: {:?}", app.moves());
    let kept: Option<f32> = app.cx.update(|cx| crate::prefs::get(cx).board_size);
    let kept = kept.expect("the size is kept");
    // The board keeps whole squares, so it may be a few pixels smaller than the size kept.
    let side = board_side(&mut app);
    assert!((fit - 120. - kept).abs() < 2., "kept {kept} of {fit}");
    assert!(
        side <= kept && kept - side < 8.,
        "drawn {side}, kept {kept}"
    );

    // Another board page draws its board at the size kept.
    app.open("Board editor");
    app.find("chess-board");
    assert_eq!(board_side(&mut app), side, "the editor's board");

    app.with_window(|window, cx| window.double_click("board-resize", cx));
    app.settle();
    let kept: Option<f32> = app.cx.update(|cx| crate::prefs::get(cx).board_size);
    assert_eq!(kept, None, "nothing kept");
    app.open("Analysis board");
    app.find("chess-board");
    assert_eq!(board_side(&mut app), fit, "as large as fits again");
}

/// Two games asked for in turn: the first, fetched last, asked to replace the second.
#[gpui_kit::test]
fn the_game_asked_for_last_stays_open(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::{STUDY, VARIANT_STUDY};
    use crate::pages::analysis::AnalysisPage;
    use gpui_kit::component::WindowExt as _;
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    let shown = |cx: &gpui_kit::App| {
        crate::shell::view::<AnalysisPage>(cx).map(|page| page.read(cx).mainline_key())
    };
    let empty = app.with_window(|_, cx| shown(cx));
    let first = app.hold_answers::<kchess_contracts::calls::LichessStudyChapter>();
    app.with_window(|window, cx| crate::pages::analysis::open_study(STUDY, "", window, cx));
    first.stop_holding();
    app.with_window(|window, cx| crate::pages::analysis::open_study(VARIANT_STUDY, "", window, cx));
    app.wait_for("the second game", |_, cx| shown(cx) != empty);
    let second = app.with_window(|_, cx| shown(cx));
    first.release();
    app.holds_for_a_while("the second game", |window, cx| {
        shown(cx) == second && !window.has_active_dialog(cx)
    });
}

/// The analysis board's page, read.
fn analysis_page<R>(
    app: &mut Harness,
    read: impl FnOnce(&crate::pages::analysis::AnalysisPage, &gpui_kit::App) -> R,
) -> R {
    app.with_window(|_, cx| {
        let page = crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board");
        read(page.read(cx), cx)
    })
}

/// Practice with the computer from a position on the board: you play the side to move, each move
/// is rated once the engine replies, the hint waits for the engine's look, and a takeback goes
/// back to your move. The scripted engine always plays e2e4 with a score of +31, so from after
/// 1.d4 Black's 1…d5 gives White +31: an inaccuracy against the +31 Black was told it had.
#[gpui_kit::test]
fn practice_with_the_computer_rates_moves_and_takes_them_back(cx: &mut gpui_kit::TestAppContext) {
    use kchess_domain::games::practice::Rating;
    let mut app = analysis(cx);
    import(
        &mut app,
        "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1",
    );
    app.wait_for("the engine to be ready to practise", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).can_practise_computer(cx))
    });
    app.click("analysis-more");
    app.click_label("Practice with the computer");
    app.find("stop-computer-practice");
    // You play Black, so the board turns to you.
    assert!(!app.white_at_bottom());
    app.wait_for("the hint", |window, _| {
        window
            .try_find("computer-practice-hint")
            .is_some_and(|hint| hint.disabled() != Some(true))
    });
    assert!(!app.enabled("computer-practice-takeback"));
    app.click_square("d7", false);
    app.click_square("d5", false);
    // The FEN imported is the game's start: practice's moves are those played since.
    let start: Vec<String> = Vec::new();
    let replied = vec!["d7d5".to_string(), "e2e4".into()];
    app.wait_for("the reply and the rating", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).is_some_and(|page| {
            page.read(cx).computer_practice_for_test()
                == Some((replied.clone(), Some(Rating::Inaccuracy)))
        })
    });
    assert_eq!(app.find("practice-rating").label(), Some("d5?! Inaccuracy"));
    // Back to your move: the engine's look at it is kept, so nothing is searched.
    app.click("computer-practice-takeback");
    let (practice, busy) = analysis_page(&mut app, |page, _| {
        (
            page.computer_practice_for_test(),
            page.computer_busy_for_test(),
        )
    });
    assert_eq!(practice, Some((start.clone(), None)));
    assert!(!busy);
    // A takeback while the engine thinks: its answer, arriving later, is not played.
    let held = app.hold_answers::<kchess_contracts::calls::BestLine>();
    app.click_square("d7", false);
    app.click_square("d5", false);
    app.wait_for("the reply's search", |_, _| held.held() == 1);
    app.click("computer-practice-takeback");
    held.release();
    app.holds_for_a_while("the move taken back", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.computer_practice_for_test() == Some((start.clone(), None))
                && page.shown_fen() == "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1"
        })
    });
    app.click("stop-computer-practice");
    app.wait_gone("stop-computer-practice");
    assert!(app.white_at_bottom());
}
