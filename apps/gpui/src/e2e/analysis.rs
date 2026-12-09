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
        kchess_ui_nav::shell::made::<crate::pages::analysis::AnalysisPage>(window, cx)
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

/// Drop `name` holding `text` on the window, and let it open.
fn drop_file(app: &mut Harness, name: &str, text: &str) -> tempfile::TempDir {
    let folder = app.drop_file(name, text.as_bytes());
    app.settle();
    folder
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

