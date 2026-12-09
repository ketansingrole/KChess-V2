//! The Database page: importing a PGN file, searching and paging its games, opening one on the
//! analysis board, the games with a position, and renaming and deleting the database.

use gpui_kit::test::TestWindowExt as _;

use super::Harness;

const GAMES: &str = r#"[Event "Tata Steel"]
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
[Date "2023.05.02"]
[White "Smith"]
[Black "Jones"]
[Result "0-1"]

1. d4 d5 2. c4 0-1
"#;

/// The games listed, by their White and Black.
fn listed(app: &mut Harness) -> Vec<String> {
    app.with_window(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .iter()
            .filter_map(|element| element.label())
            .filter(|label| label.contains(" against ") && !label.starts_with("Actions for "))
            .map(str::to_string)
            .collect()
    })
}

pub(super) fn wait_for_listed(app: &mut Harness, what: &str, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|game| game.to_string()).collect();
    app.wait_for(what, |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        let shown: Vec<String> = window
            .elements()
            .iter()
            .filter_map(|element| element.label())
            .filter(|label| label.contains(" against ") && !label.starts_with("Actions for "))
            .map(str::to_string)
            .collect();
        shown == expected
    });
}

const CARLSEN_GUKESH: &str = "Carlsen, Magnus against Gukesh D, 1-0";
const GUKESH_CARLSEN: &str = "Gukesh D against Carlsen, Magnus, 1/2-1/2";
const SMITH_JONES: &str = "Smith against Jones, 0-1";

/// `GAMES` imported on the Database page, listed newest first.
pub(super) fn import_games(app: &mut Harness) {
    import_pgn(app, GAMES, &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES]);
}

/// `pgn` imported on the Database page, whose games are then listed as `newest_first`.
pub(super) fn import_pgn(app: &mut Harness, pgn: &str, newest_first: &[&str]) {
    app.open("Game database");
    app.find("gamedb-import");
    assert!(!app.shows("database-delete"), "nothing to delete yet");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("tata.pgn");
    std::fs::write(&path, pgn).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    wait_for_listed(app, "every game, newest first", newest_first);
}

/// A PGN file imported on the page lists its games, newest first; the filters narrow them; a
/// game opens on the analysis board, whose "Games with this position" comes back to the games
/// that reached it (here by two move orders); and the database is deleted after asking.
#[gpui_kit::test]
fn a_database_is_imported_searched_opened_and_deleted(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    import_games(&mut app);

    // One player's games, then only those they won, then every game again.
    app.click_label("Player");
    app.type_text("carlsen");
    wait_for_listed(
        &mut app,
        "Carlsen's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );
    app.click_label("White won");
    wait_for_listed(&mut app, "Carlsen's win", &[CARLSEN_GUKESH]);
    app.click("database-clear");
    wait_for_listed(
        &mut app,
        "every game again",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );
    assert!(!app.shows("database-clear"));

    // A game opens on the board; the position after 2...Nc6 lists both games that reached it.
    app.click_label(CARLSEN_GUKESH);
    app.wait_for_page(crate::pages::Page::Analysis);
    app.click("tree-e2e4 e7e5 g1f3 b8c6");
    app.click("analysis-more");
    app.click_label("Games with this position");
    app.wait_for_page(crate::pages::Page::Database);
    wait_for_listed(
        &mut app,
        "the games with the position",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );
    app.click("database-position-clear");
    wait_for_listed(
        &mut app,
        "every game without the position",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );

    // Deleting asks first; then the page offers an import again.
    app.click("database-delete");
    app.click_label("Delete");
    app.wait_gone("database-delete");
    app.find("gamedb-import");
    assert!(listed(&mut app).is_empty());
}

/// The core's report of an import's progress, as every window receives it.
pub(super) fn report_import(
    app: &mut Harness,
    phase: kchess_contracts::types::GameDbPhase,
    games: u64,
) {
    use crate::core::{AppCore, ClientEvent, CoreEvent};
    app.cx.update(|cx| {
        let core = cx.global::<AppCore>().clone();
        let progress = kchess_contracts::types::GameDbProgress {
            phase,
            database: "big".to_string(),
            games,
            skipped: 0,
            bytes: games * 200,
            total_bytes: Some(48_000_000),
            message: None,
        };
        core.events.update(cx, |_, cx| {
            cx.emit(ClientEvent::Event(CoreEvent::GameDbProgress(progress)))
        });
    });
}

/// The import's progress line as the page draws it.
pub(super) fn wait_for_progress(app: &mut Harness, expected: &str) {
    app.wait_for(expected, |window, _| {
        window
            .try_find("gamedb-status")
            .is_some_and(|line| line.label() == Some(expected))
    });
}

/// The databases listed now, by name and games.
fn databases(app: &mut Harness) -> Vec<(String, u64)> {
    app.cx.update(|cx| {
        cx.global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .map(|info| (info.name.clone(), info.games))
            .collect()
    })
}

fn wait_for_databases(app: &mut Harness, what: &str, expected: &[(&str, u64)]) {
    let expected: Vec<(String, u64)> = expected
        .iter()
        .map(|(name, games)| (name.to_string(), *games))
        .collect();
    let started = std::time::Instant::now();
    while databases(app) != expected {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "{what}: {:?}",
            databases(app)
        );
        app.settle();
    }
}

const SHAPED: &str = r#"[Date "2024.03.01"]
[White "Carlsbad"]
[Black "A"]
[Result "1/2-1/2"]
[TimeControl "5400+30"]

1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 Nbd7 7. cxd5 exd5 8. Bd3 c6
9. Qc2 Re8 10. O-O Nf8 1/2-1/2

[Date "2024.02.01"]
[White "Isolated"]
[Black "B"]
[Result "1-0"]
[TimeControl "180+2"]

1. d4 d5 2. c4 e6 3. Nc3 c5 4. cxd5 exd5 5. Nf3 Nc6 6. g3 Nf6 7. Bg2 Be7 8. O-O O-O
9. dxc5 Bxc5 10. Na4 Be7 11. Be3 Re8 12. Rc1 Bg4 1-0

[Date "2024.01.01"]
[White "Ending"]
[Black "C"]
[Result "1/2-1/2"]
[TimeControl "60"]
[SetUp "1"]
[FEN "4k3/8/3b4/8/8/8/8/R3K3 w - - 0 1"]

1. Ra8+ Ke7 2. Ra7+ Kd8 3. Ra8+ Ke7 1/2-1/2
"#;

/// Picks the choice `down` below the one chosen in the list named `label`, by keyboard.
fn choose(app: &mut Harness, label: &str, down: usize) {
    app.click_label(label);
    for _ in 0..down {
        app.press("down");
    }
    app.press("enter");
}

/// Practice's repertoire trainer on a new study of `pgn`, as `color`; the study's id.
fn train_repertoire(app: &mut Harness, pgn: &str, color: &str) -> String {
    let made = std::rc::Rc::new(std::cell::RefCell::new(None));
    let pgn = pgn.to_string();
    app.cx.update(|cx| {
        let save = cx
            .global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .command(kchess_contracts::types::StudyCommand::Save {
                name: "Repertoire".into(),
                pgn,
                id: None,
                chapter_id: None,
            });
        let made = made.clone();
        cx.spawn(async move |_| {
            let answer = save.await.expect("the study is saved");
            *made.borrow_mut() = answer.id;
        })
        .detach();
    });
    app.wait_for("the study", |_, _| made.borrow().is_some());
    let id = made.borrow().clone().expect("its id");
    app.with_window(|window, cx| {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireColor(Some(color.into())),
        );
        kchess_ui_nav::link::follow(
            kchess_ui_nav::link::Link::TrainStudy(id.clone()),
            window,
            cx,
        );
    });
    id
}

/// Waits for study `id`'s first chapter to be saved as `pgn`.
fn wait_for_chapter(app: &mut Harness, id: &str, pgn: &str) {
    let id = id.to_string();
    app.wait_for("the chapter saved", |_, cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .study(&id)
            .and_then(|study| study.chapters.first())
            .is_some_and(|chapter| chapter.pgn.contains(pgn))
    });
}

/// Your games, each its id, its moves from the start and its result, played with White as
/// "You" and saved to Your games, which the Game database page then lists.
fn save_your_games(app: &mut Harness, games: &[(&str, &[&str], &str)]) {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    for (id, moves, result) in games {
        let game = serde_json::json!({
            "id": id, "source": "computer", "startedAt": 1_761_091_200_000_i64,
            "updatedAt": 1_761_091_260_000_i64, "white": "You", "black": "Stockfish",
            "result": result, "reason": "Checkmate", "timeControl": "-", "finished": true,
            "setup": { "variant": "standard", "fen": start }, "moves": moves,
        });
        app.request(kchess_contracts::calls::SaveArchivedGame {
            game: kchess_contracts::check::ArchivedGame(game),
        });
    }
    app.open("Game database");
    let count = games.len() as u64;
    wait_for_databases(app, "Your games", &[("Your games", count)]);
}

/// Choose `label` from the Database page's Add games menu.
pub(super) fn add_games(app: &mut Harness, label: &str) {
    app.click("database-add");
    app.click_label(label);
}

