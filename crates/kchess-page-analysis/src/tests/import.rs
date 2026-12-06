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

/// A pasted FEN starts a new analysis there.
#[gpui_kit::test]
fn a_pasted_position_is_set_up(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    import(&mut board, AFTER_E4);
    board.after_animations();
    assert!(!board.dialog_open());
    assert_eq!(board.fen(), AFTER_E4);
    assert!(!board.pgn().contains("Nc6"), "the game before is gone");
}

/// Text that is no game or position, a position no game can reach and a variant KChess doesn't
/// play each keep the dialog open with why; the board keeps its game.
#[gpui_kit::test]
fn what_cannot_be_read_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    for (text, why) in [
        (
            "1. e4 e5 2. Ke3 *",
            "Use a valid FEN or one PGN game with legal moves, under 2 MB",
        ),
        (
            "[Variant \"Bughouse\"]\n\n1. e4 e5 *",
            "KChess doesn't play this variant",
        ),
    ] {
        import(&mut board, text);
        assert!(board.dialog_open(), "{text}");
        assert_eq!(board.label("import-error").as_deref(), Some(why), "{text}");
        board.click("import-cancel");
        board.after_animations();
    }
    // Two white kings and no black one.
    import(&mut board, "4k3/8/8/8/8/8/8/K3K3 w - - 0 1");
    assert!(board.dialog_open());
    assert!(
        board.label("import-error").is_some(),
        "a problem with the position"
    );
    assert!(board.pgn().contains("Nc6"), "{}", board.pgn());
}

/// A dropped file's text is imported as if pasted.
#[gpui_kit::test]
fn a_dropped_file_is_imported(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.on_page(|page, window, cx| page.import_text(AFTER_E4.into(), window, cx));
    board.after_animations();
    assert!(!board.dialog_open());
    assert_eq!(board.fen(), AFTER_E4);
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

/// A link whose game cannot be fetched keeps the dialog open with why.
#[gpui_kit::test]
fn a_game_that_cannot_be_fetched_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board
        .script
        .fail::<calls::ExportGame>("Lichess could not be reached");
    import(&mut board, "https://lichess.org/abcdefgh");
    assert!(board.dialog_open());
    let error = board.label("import-error").unwrap_or_default();
    assert!(error.starts_with("Could not fetch that game"), "{error}");
    assert!(error.contains("Lichess could not be reached"), "{error}");
    assert_eq!(board.san(), "");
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

/// A Lichess study link fetches that chapter; one whose moves cannot be read says so.
#[gpui_kit::test]
fn a_lichess_study_link_fetches_its_chapter(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board
        .script
        .answer::<calls::LichessStudyChapter>(ChapterInput {
            name: "Ruy Lopez".into(),
            pgn: "1. e4 e5 2. Nf3 Nc6 3. Bb5 *".into(),
        });
    import(&mut board, "https://lichess.org/study/abcdefgh/ijklmnop");
    board.after_animations();
    assert!(!board.dialog_open());
    let asked = board.script.calls::<calls::LichessStudyChapter>();
    assert_eq!(
        asked[0],
        [serde_json::json!("abcdefgh"), serde_json::json!("ijklmnop")]
    );
    assert!(board.pgn().contains("Bb5"), "{}", board.pgn());

    board
        .script
        .answer::<calls::LichessStudyChapter>(ChapterInput {
            name: "Bughouse".into(),
            pgn: "[Variant \"Bughouse\"]\n\n1. e4 e5 *".into(),
        });
    import(&mut board, "https://lichess.org/study/abcdefgh/qrstuvwx");
    assert!(board.dialog_open());
    assert_eq!(
        board.label("import-error").as_deref(),
        Some("KChess doesn't play this variant")
    );
    board
        .script
        .fail::<calls::LichessStudyChapter>("That study is private");
    board.click("import-run");
    let error = board.label("import-error").unwrap_or_default();
    assert!(error.starts_with("Could not fetch that study"), "{error}");
}

/// A Chess.com game link is opened from the synced games; one not synced says so, and, with no
/// Chess.com player yet, offers to add one.
#[gpui_kit::test]
fn a_chesscom_link_opens_the_synced_game(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.script.answer::<calls::SyncedGame>(None);
    import(&mut board, "https://www.chess.com/game/live/123456789");
    board.after_animations();
    assert!(
        !board.dialog_open(),
        "the dialog leaves it to the synced games"
    );
    let asked = board.script.calls::<calls::SyncedGame>();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(board.shows_label("Add player"), "{:?}", board.labels());
    assert_eq!(board.san(), "", "nothing opened");
}
