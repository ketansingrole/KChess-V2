//! Importing onto the board: a game or a position pasted, a Lichess game or study fetched by its
//! link, a Chess.com link opened from the synced games, and what is refused and why.

use kchess_contracts::calls;
use kchess_contracts::types::ChapterInput;

use super::{AFTER_E4, Board, GAME, open};

const FIELD: &str = "FEN, PGN or Lichess link";

/// Import opened, `text` typed and Import pressed.
fn import(board: &mut Board, text: &str) {
    board.click("analysis-import");
    assert!(board.dialog_open(), "the import dialog");
    board.click_label(FIELD);
    board.type_text(text);
    board.click("import-run");
}

/// A pasted game opens on the board from its start, with its variation and comment, and the
/// dialog closes; Import waits for something to import.
#[gpui_kit::test]
fn a_pasted_game_opens_from_its_start(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.click("analysis-import");
    assert_eq!(board.disabled("import-run"), Some(true), "nothing typed");
    board.click_label(FIELD);
    board.type_text(GAME);
    assert!(board.enabled("import-run"));
    board.click("import-run");
    board.after_animations();
    assert!(!board.dialog_open());
    assert_eq!(board.san(), "", "from its start");
    let labels = board.labels();
    for label in ["e4", "c5", "Develops", "Nc6"] {
        assert!(
            labels.iter().any(|shown| shown == label),
            "{label}: {labels:?}"
        );
    }
}

/// A Lichess game link fetches that game and opens it facing as linked, at the move linked; the
/// review knows it as that Lichess game.
#[gpui_kit::test]
fn a_lichess_game_link_fetches_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board
        .script
        .answer::<calls::ExportGame>(format!("[White \"Ann\"]\n[Black \"Bob\"]\n\n{GAME}"));
    import(&mut board, "https://lichess.org/abcdefgh/black#3");
    board.after_animations();
    assert!(!board.dialog_open());
    let asked = board.script.calls::<calls::ExportGame>();
    assert_eq!(asked, [vec![serde_json::json!("abcdefgh")]]);
    assert_eq!(board.san(), "Nf3", "the third move");
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );
    assert_eq!(board.read(|page| page.header("White")), "Ann");
}

/// A fetch cancelled before Lichess answered is dropped: the board stays as it was.
#[gpui_kit::test]
fn a_cancelled_fetch_is_not_opened(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    board
        .script
        .answer::<calls::ExportGame>("1. d4 d5 *".into());
    let held = board.script.hold::<calls::ExportGame>();
    import(&mut board, "https://lichess.org/abcdefgh");
    assert!(board.dialog_open(), "waiting for Lichess");
    board.click("import-cancel");
    board.after_animations();
    assert!(!board.dialog_open());
    drop(held);
    board.settle();
    assert!(board.pgn().contains("Nc6"), "{}", board.pgn());
    assert!(!board.read(|page| page.importing.is_some()));
}

