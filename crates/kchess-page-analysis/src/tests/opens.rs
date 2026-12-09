//! What other pages put on the board (`kchess_ui_board::analysis::open`): a game, a line, a
//! position set up, a Lichess game or study chapter, a library study at a line, a new study and
//! a reviewed game to practise; asking first before unsaved analysis is replaced; and the board
//! reopened as the profile kept it.

use kchess_contracts::calls;
use kchess_contracts::types::{
    AnalysisSession, ChapterInput, Library, MistakeGame, SessionDocument, Study, StudyChapter,
    StudyCommandResult,
};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_board::analysis::{Open, Opening};

use super::{AFTER_E4, Board, GAME, open, open_board};

/// `open` sent to the board, as another page sends it.
fn send(board: &mut Board, open: Open) {
    board.in_window(move |window, cx| kchess_ui_board::analysis::open(open, window, cx));
    board.after_animations();
}

/// `send`, allowed to replace the moves on the board when it asks.
fn replace(board: &mut Board, open: Open) {
    send(board, open);
    if board.dialog_open() {
        board.press("enter");
        board.after_animations();
    }
}

fn pgn(text: &str) -> Open {
    Open::Pgn {
        pgn: text.into(),
        opening: Opening::default(),
        unreadable: true,
    }
}

fn notifications(board: &mut Board) -> usize {
    use gpui_kit::component::WindowExt as _;
    board.drawn(|window, cx| window.notifications(cx).len())
}

/// A game sent opens and the board is shown; one sent over unsaved moves asks first, and
/// replaces them only once allowed.
#[gpui_kit::test]
fn a_game_sent_replaces_unsaved_moves_only_once_allowed(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    send(&mut board, pgn(GAME));
    assert!(board.pgn().contains("Develops"));
    assert_eq!(board.opened(), ["Analysis"]);

    // Moves of your own on the board are unsaved analysis.
    board.drag_square("d2", "d4", true);
    send(&mut board, pgn("1. c4 *"));
    assert!(board.dialog_open(), "asked first");
    board.press("escape");
    board.after_animations();
    assert!(!board.pgn().contains("c4"), "kept: {}", board.pgn());
    send(&mut board, pgn("1. c4 *"));
    board.press("enter");
    board.after_animations();
    assert!(board.pgn().contains("1. c4"), "{}", board.pgn());
}

/// A library study's chapter sent at a line opens there, the moves it lacks added; a new study
/// sent is an empty board kept as one.
#[gpui_kit::test]
fn a_study_line_and_a_new_study_open(cx: &mut gpui_kit::TestAppContext) {
    let study = Study {
        id: "s".into(),
        name: "Openings".into(),
        pgn: String::new(),
        chapters: vec![StudyChapter {
            id: "c".into(),
            name: "Italian".into(),
            pgn: "1. e4 e5 *".into(),
        }],
        updated_at: 0.into(),
        cloud: None,
    };
    let library = Library {
        studies: vec![study.clone()],
        ..Library::default()
    };
    let mut board = open_board(cx, library, move |script| {
        script.on::<calls::StudyCommand>(move |call| {
            let mut made = study.clone();
            made.id = "new".into();
            if let kchess_contracts::types::StudyCommand::Save { name, .. } = call.command {
                made.name = name;
            }
            Ok(StudyCommandResult {
                id: Some("new".into()),
                conflict: None,
                removed: None,
                studies: vec![study.clone(), made],
                order: None,
            })
        });
    });
    send(
        &mut board,
        Open::StudyLine {
            study: "s".into(),
            chapter: "c".into(),
            moves: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
        },
    );
    assert_eq!(board.read(|page| page.study_id().to_string()), "s");
    assert_eq!(board.san(), "Nf3", "the line, its last move added");
    send(&mut board, Open::NewStudy("Endgames".into()));
    assert_eq!(board.read(|page| page.study_id().to_string()), "new");
    assert_eq!(board.san(), "");
    let saved = board.script.calls::<calls::StudyCommand>();
    assert!(
        saved.iter().any(|call| call[0]["name"] == "Endgames"),
        "{saved:?}"
    );
}

/// The board opens as the profile kept it: its game, the move shown and its side.
#[gpui_kit::test]
fn the_board_reopens_as_it_was_left(cx: &mut gpui_kit::TestAppContext) {
    let board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::Session>(Some(SessionDocument::Analysis(AnalysisSession {
            pgn: GAME.into(),
            path: "e2e4 e7e5".into(),
            orientation: shakmaty::Color::Black,
            study: String::new(),
            chapter: String::new(),
        })));
    });
    let mut board = board;
    board.settle();
    assert!(board.pgn().contains("Develops"));
    assert_eq!(board.san(), "e5");
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );
}
