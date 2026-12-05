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

/// An import's progress shows on the Database page as the core reports it, with a database
/// already shown. The page drew it again only when the list or the shown database changed, so
/// no progress showed until the page was opened again, and then it stopped at one count while
/// the import ran on.
#[gpui_kit::test]
fn an_imports_progress_follows_the_core_with_a_database_shown(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::GameDbPhase;
    let mut app = Harness::start(cx);
    import_games(&mut app);

    report_import(&mut app, GameDbPhase::Reading, 0);
    wait_for_progress(&mut app, "Importing · 0 games");
    report_import(&mut app, GameDbPhase::Reading, 85_000);
    wait_for_progress(&mut app, "Importing · 85,000 games");
    report_import(&mut app, GameDbPhase::Reading, 170_000);
    wait_for_progress(&mut app, "Importing · 170,000 games");
    report_import(&mut app, GameDbPhase::Indexing, 240_000);
    wait_for_progress(&mut app, "Building the opening tree · 240,000 games");
    report_import(&mut app, GameDbPhase::Cancelled, 0);
    app.wait_for("Import PGN offered again", |window, _| {
        window.try_find("gamedb-status").is_none() && window.try_find("gamedb-import").is_some()
    });
}

/// A status read asked before another window renamed a database, answered after the read the
/// rename started, no longer shows the old name: every read shared one turn, and the last to
/// arrive was shown.
#[gpui_kit::test]
fn an_earlier_status_read_does_not_undo_a_rename_elsewhere(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls::{GameDbRename, GameDbStatus};
    use kchess_contracts::check::{DatabaseId, DatabaseName};
    use kchess_ui_board::game_db::GameDbHandle;
    let mut app = Harness::start(cx);
    app.open("Game database");
    import_games(&mut app);
    let names = |cx: &gpui_kit::App| -> Vec<String> {
        cx.global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .map(|database| database.name.clone())
            .collect()
    };
    let id = app.cx.update(|cx| {
        cx.global::<GameDbHandle>().0.read(cx).databases(cx)[0]
            .id
            .clone()
    });
    let early = app.hold_answers::<GameDbStatus>();
    app.cx.update(|cx| {
        let db = cx.global::<GameDbHandle>().0.clone();
        db.update(cx, |db, cx| db.refresh(cx));
    });
    early.stop_holding();
    app.request(GameDbRename {
        database: DatabaseId(id),
        name: DatabaseName("Renamed elsewhere".into()),
    });
    app.changed_elsewhere(&[kchess_contracts::types::ProfileArea::GameDb]);
    let renamed = |cx: &gpui_kit::App| names(cx) == ["Renamed elsewhere"];
    app.wait_for("the database renamed elsewhere", |_, cx| renamed(cx));
    early.release();
    app.holds_for_a_while("the new name", |_, cx| renamed(cx));
}

/// The database shown is renamed from the page: another database's name, whatever its case, is
/// refused in the dialog, which stays open; a new name closes it and shows in the picker and in
/// Manage, which renames too.
#[gpui_kit::test]
fn a_database_is_renamed_unless_another_has_the_name(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls::GameDbImport;
    use kchess_contracts::check::{DatabaseName, PgnFilePath};
    use kchess_contracts::types::ProfileArea;
    use kchess_ui_board::game_db::GameDbHandle;
    let mut app = Harness::start(cx);
    import_games(&mut app);
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("club.pgn");
    std::fs::write(&path, GAMES).expect("the file");
    app.request(GameDbImport {
        path: PgnFilePath(path.to_string_lossy().into_owned()),
        into: None,
        name: Some(DatabaseName("Club games".into())),
    });
    app.changed_elsewhere(&[ProfileArea::GameDb]);
    let names = |cx: &gpui_kit::App| -> Vec<String> {
        cx.global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .map(|database| database.name.clone())
            .collect()
    };
    app.wait_for("both databases listed", |_, cx| {
        names(cx) == ["Club games", "tata"]
    });

    app.click("database-rename");
    app.fill_in_dialog("Name", "CLUB games");
    app.click("name-confirm");
    assert_eq!(
        app.find("name-error").label(),
        Some("Another database is named “CLUB games”.")
    );
    assert_eq!(app.cx.update(|cx| names(cx)), ["Club games", "tata"]);
    app.fill_in_dialog("Name", "Tata Steel 2024");
    app.click("name-confirm");
    app.wait_gone("name-confirm");
    app.wait_for("the new name listed", |_, cx| {
        names(cx) == ["Club games", "Tata Steel 2024"]
    });

    // Manage renames each database too.
    app.click("database-manage");
    app.click(("manage-rename", 0usize));
    app.fill_in_dialog("Name", "Club 2023");
    app.click("name-confirm");
    app.wait_for("the name from Manage", |_, cx| {
        names(cx) == ["Club 2023", "Tata Steel 2024"]
    });
    let row = app
        .find(("manage-database", 0usize))
        .label()
        .unwrap_or_default()
        .to_string();
    assert!(row.starts_with("Club 2023, "), "{row}");
}

/// Every game database is listed to manage, with where it came from, its games and size, and
/// their total: from the Database page and from Settings → Data, which shows the total too.
/// Deleting one there asks first, then leaves the list and the page without it.
#[gpui_kit::test]
fn the_databases_are_listed_with_their_size_to_manage(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    // Offered before there is any database, so it is found before the first download.
    app.open("Game database");
    app.find("database-manage");
    import_games(&mut app);
    let bytes = app.cx.update(|cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)[0]
            .bytes
    });
    assert!(bytes > 0, "a database takes room");
    let size = crate::widgets::format_bytes(bytes as f64);

    app.click("database-manage");
    let row = app
        .find(("manage-database", 0usize))
        .label()
        .unwrap_or_default()
        .to_string();
    assert!(
        row.contains(&format!("Imported · 3 games · {size}")),
        "{row}"
    );
    // An imported file has nothing to fetch again.
    assert!(!app.shows(("manage-update", 0usize)));
    assert_eq!(
        app.find("manage-total").label(),
        Some(format!("Total {size}").as_str())
    );
    app.press("escape");
    app.wait_gone("manage-total");

    // Settings → Storage lists them with every other download, and counts them in the total.
    app.open_settings("Storage");
    assert_eq!(
        app.find("storage-databases").label(),
        Some(format!("Game databases, 1 database · {size}").as_str())
    );
    let total = app
        .find("storage-total")
        .label()
        .unwrap_or_default()
        .to_string();
    assert!(total.starts_with("KChess uses "), "{total}");
    app.click("storage-databases-manage");
    app.wait_for_page(crate::pages::Page::Database);
    app.click(("manage-delete", 0usize));
    app.click_label("Delete");
    app.wait_gone(("manage-database", 0usize));
    app.press("escape");
    app.find("gamedb-import");
    assert!(!app.shows("database-delete"));
}

/// 2026-11-25: opened as the app started, the Database page asked for its games before Lichess
/// had answered whether a game was in progress, was refused ("until your Lichess game status is
/// verified") and showed that until a filter changed. Refused while help is held back, the games
/// are listed once it is lent, with nothing touched.
#[gpui_kit::test]
fn games_refused_while_help_was_held_back_are_listed_once_it_is_lent(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::online::Pause;
    let mut app = Harness::start(cx);
    import_games(&mut app);
    let lichess = app.connect_with("Tester", false, |session| session.fail_check = true);
    app.wait_for("the check for a game in progress to fail", |_, cx| {
        crate::online::handle(cx).read(cx).pause() == Some(Pause::Unverified)
    });
    app.open("Game database");
    app.click_label("Player");
    app.type_text("carlsen");
    wait_for_listed(&mut app, "the search to be refused", &[]);

    // Lichess answers when the app checks again on its own.
    lichess.lock().fail_check = false;
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(16));
    wait_for_listed(
        &mut app,
        "Carlsen's games once help is lent",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );
}

/// A PGN file dropped on the Database page is imported, however many games it has, where on
/// another page it would open on the analysis board.
#[gpui_kit::test]
fn a_pgn_file_dropped_on_the_page_is_imported(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Game database");
    app.find("gamedb-import");
    let _folder = app.drop_file("club.pgn", GAMES.as_bytes());
    wait_for_listed(
        &mut app,
        "the dropped file's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );
    app.find("database-delete");
}

/// A `.pgn.bz2`, as FICS packs its games, dropped on the Database page is imported, named
/// after the file.
#[gpui_kit::test]
fn a_bzip2_pgn_file_dropped_on_the_page_is_imported(cx: &mut gpui_kit::TestAppContext) {
    use std::io::Write as _;
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    encoder.write_all(GAMES.as_bytes()).expect("packs");
    let packed = encoder.finish().expect("packed");
    let mut app = Harness::start(cx);
    app.open("Game database");
    app.find("gamedb-import");
    let _folder = app.drop_file(
        "ficsgamesdb_2024_standard2000_nomovetimes_1.pgn.bz2",
        &packed,
    );
    wait_for_listed(
        &mut app,
        "the dropped file's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );
    app.wait_for_app("its database, named after the file", |cx| {
        let db = cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx);
        db.databases(cx)
            .iter()
            .any(|info| info.name == "ficsgamesdb_2024_standard2000_nomovetimes_1")
    });
}

/// The downloads and the import stay where they were drawn when a database is listed after the
/// page first drew ("Your games" is built as games sync): in a wide window, the database's
/// choice, count and Delete joined their row, which then took two lines and pushed the master
/// and engine games and the import down to the second.
#[gpui_kit::test]
fn the_downloads_hold_still_when_a_database_is_listed(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{px, size};
    const ACTIONS: [&str; 2] = ["gamedb-import", "database-add"];
    fn places(app: &mut Harness) -> Vec<gpui_kit::Point<gpui_kit::Pixels>> {
        ACTIONS
            .iter()
            .map(|&id| app.find(id).bounds().origin)
            .collect()
    }
    let mut app = Harness::start(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(1320.), px(880.)));
    app.open("Game database");
    let before = places(&mut app);
    let _folder = app.drop_file("club.pgn", GAMES.as_bytes());
    wait_for_listed(
        &mut app,
        "the dropped file's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );
    app.find("database-delete");
    assert_eq!(places(&mut app), before);
}

/// A `.zip` or a `.7z` of PGN files dropped on the Database page is imported as one database,
/// named after the archive, with the games of every PGN file in it.
#[gpui_kit::test]
fn an_archive_of_pgn_files_dropped_on_the_page_is_imported(cx: &mut gpui_kit::TestAppContext) {
    use std::io::Write as _;
    let (tata, club) = GAMES.split_at(GAMES.find("[Event \"Club\"]").expect("the club game"));
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // The first file ends without a line ending: its last game stays apart from the next file's.
    for (name, text) in [("twic/tata.pgn", tata.trim_end()), ("twic/club.pgn", club)] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .expect("starts");
        writer.write_all(text.as_bytes()).expect("writes");
    }
    let zipped = writer.finish().expect("finishes").into_inner();
    let mut app = Harness::start(cx);
    app.open("Game database");
    app.find("gamedb-import");
    let _folder = app.drop_file("twic1620g.zip", &zipped);
    wait_for_listed(
        &mut app,
        "the games of both files",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );
    let names = |app: &mut Harness| -> Vec<String> {
        app.with_window(|_, cx| {
            let mut names: Vec<String> = cx
                .global::<kchess_ui_board::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .map(|info| info.name.clone())
                .collect();
            names.sort();
            names
        })
    };
    assert_eq!(names(&mut app), ["twic1620g"]);

    // The core's own `.7z` fixture (`crates/kchess-core-gamedb/src/gamedb/fixtures/README.md`).
    let packed =
        include_bytes!("../../../../crates/kchess-core-gamedb/src/gamedb/fixtures/many.7z");
    let _folder = app.drop_file("Lumbra OTB Elite.7z", packed);
    app.wait_for_app("the 7z's database", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .len()
            == 2
    });
    assert_eq!(names(&mut app), ["Lumbra OTB Elite", "twic1620g"]);
}

/// A player's games, downloaded from Lichess to prepare against them, make a database of their
/// own. It opens on their games, with their name as the player filter, and offers to update
/// them; an unknown player is refused by name, leaving no database.
#[gpui_kit::test]
fn a_players_games_are_downloaded_to_prepare_against_them(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::SCOUTED;
    let mut app = Harness::start(cx);
    app.open("Game database");
    add_games(&mut app, "Player's games…");
    app.fill_in_dialog("Username", "Nobody_Here");
    app.click("player-download");
    app.wait_for_app("the refusal", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .error(cx)
            .is_some_and(|error| error.contains("No Lichess player is called Nobody_Here"))
    });

    add_games(&mut app, "Player's games…");
    app.fill_in_dialog("Username", SCOUTED);
    app.click("player-download");
    wait_for_listed(
        &mut app,
        "their games, newest first",
        &[
            "Rival against Scouted_Player, 0-1",
            "Scouted_Player against Rival, 1-0",
        ],
    );
    app.wait_for_app("their database, made from the request", |cx| {
        let db = cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx);
        db.databases(cx).len() == 1
            && db.databases(cx)[0].source == kchess_contracts::types::DatabaseSource::Player
            && db.databases(cx)[0].name == "Scouted_Player · Lichess"
            && db.databases(cx)[0]
                .player
                .as_ref()
                .is_some_and(|player| player.rated && player.months == Some(12))
    });
    app.wait_for("their name as the filter", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .try_find_by_label("Player")
            .is_some_and(|input| input.value() == Some(SCOUTED))
    });
    app.find("database-update-player");
}

/// The player download offers names: the Lichess players whose names start with what is typed,
/// which Chess.com has no search for, and once a player's games are in, that player as a recent
/// one on their site. Picking a name puts it in the field.
#[gpui_kit::test]
fn the_player_download_offers_names_to_pick(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::SCOUTED;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    let mut app = Harness::start(cx);
    app.online();
    app.open("Game database");
    add_games(&mut app, "Player's games…");
    app.fill_in_dialog("Username", "mag");
    assert_eq!(
        app.find(("player-match", 0usize)).label(),
        Some("GM MagnusCarlsen, online")
    );
    // Chess.com has no name search: its matches go with Lichess.
    app.click(("player-site", 1usize));
    app.wait_for("the Lichess matches to go", |window, _| {
        window.try_find(("player-match", 0usize)).is_none()
    });
    // Back on Lichess, the list is under the field again once it has the keys.
    app.click(("player-site", 0usize));
    app.click_label("Username");
    app.click(("player-match", 1usize));
    app.wait_for("the picked name in the field", |window, _| {
        window
            .try_find_by_label("Username")
            .is_some_and(|input| input.value() == Some("MagicMike"))
            && window.try_find(("player-match", 0usize)).is_none()
    });

    // Enter downloads, as the button does.
    app.fill_in_dialog("Username", SCOUTED);
    app.press("enter");
    app.wait_for_app("their database", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .len()
            == 1
    });
    // Their name is offered next time on Lichess, not on Chess.com.
    // Emptied, the field lists them under it.
    add_games(&mut app, "Player's games…");
    app.click_label("Username");
    app.press("secondary-a");
    app.press("backspace");
    assert_eq!(app.find(("player-recent", 0usize)).label(), Some(SCOUTED));
    app.click(("player-site", 1usize));
    app.wait_for("no Lichess name on Chess.com", |window, _| {
        window.try_find(("player-recent", 0usize)).is_none()
    });
}

/// Broadcast games, in the Add games menu, downloads Lichess's broadcast archive (here the
/// stand-in's one month) into a database of their own, whose games are listed with the archive's
/// attribution; the menu then offers to bring in newer months.
#[gpui_kit::test]
fn the_broadcast_games_are_downloaded_and_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Game database");
    add_games(&mut app, "Broadcast games · 770 MB");
    wait_for_listed(
        &mut app,
        "the broadcast games, newest first",
        &[
            "Caruana, Fabiano against Firouzja, Alireza, 1/2-1/2",
            "Firouzja, Alireza against Caruana, Fabiano, 1-0",
        ],
    );
    app.wait_for_app("the archive's attribution", |cx| {
        let db = cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx);
        db.databases(cx).iter().any(|info| {
            info.source == kchess_contracts::types::DatabaseSource::Master
                && info
                    .attribution
                    .as_deref()
                    .is_some_and(|text| text.contains("CC BY-SA"))
        })
    });
    app.click("database-add");
    app.wait_for("the menu to update them", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .iter()
            .any(|element| element.label() == Some("Update broadcast games"))
    });
}

/// Every test's disk has room, whatever the disk running it has: one filled by a build made a
/// download ask first, and the test waited for an answer it never gave.
#[gpui_kit::test]
fn a_test_has_room_whatever_the_real_disk_has(cx: &mut gpui_kit::TestAppContext) {
    let app = Harness::start(cx);
    let free = app.cx.update(|cx| {
        cx.try_global::<kchess_ui_board::room::PinnedFreeSpace>()
            .map(|pinned| pinned.0)
    });
    let broadcasts = 100 * 1024 * 1024 * 1024;
    assert_eq!(
        kchess_ui_board::room::short_of_room(free, Some(broadcasts)),
        None
    );
}

/// With the disk almost full, a download asks first, saying how much is free: Cancel leaves
/// everything as it was, and Download anyway downloads.
#[gpui_kit::test]
fn a_download_asks_first_when_the_disk_is_almost_full(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let mut app = Harness::start(cx);
    app.open("Game database");
    // The disk then reads as having 1 GB free.
    app.cx
        .update(|cx| cx.set_global(kchess_ui_board::room::PinnedFreeSpace(1024 * 1024 * 1024)));
    add_games(&mut app, "Engine games · 27 MB");
    app.wait_for("the warning", |window, _| {
        window.try_find_by_label("Download anyway").is_some()
    });
    app.click_label("Cancel");
    app.wait_for("the warning to go", |window, _| {
        window.try_find_by_label("Download anyway").is_none()
    });
    assert!(
        app.cx.update(|cx| !cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .busy(cx)),
        "nothing downloads"
    );

    add_games(&mut app, "Engine games · 27 MB");
    app.click_label("Download anyway");
    app.wait_for_app("the engine games in", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|info| info.source == kchess_contracts::types::DatabaseSource::Tcec)
    });
}

/// Engine games, in the Add games menu, downloads TCEC's latest release into a database of its
/// own: its standard competition games alone, listed with the release's attribution; the menu then
/// offers to update them.
#[gpui_kit::test]
fn the_engine_games_are_downloaded_and_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Game database");
    add_games(&mut app, "Engine games · 27 MB");
    wait_for_listed(
        &mut app,
        "the competition game alone",
        &["Stockfish dev against LCZero 0.32, 1-0"],
    );
    app.wait_for_app("the release's attribution", |cx| {
        let db = cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx);
        db.databases(cx).iter().any(|info| {
            info.source == kchess_contracts::types::DatabaseSource::Tcec
                && info.games == 1
                && info
                    .attribution
                    .as_deref()
                    .is_some_and(|text| text.contains("CC BY-SA 3.0"))
        })
    });
    app.click("database-add");
    app.wait_for("the menu to update them", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .iter()
            .any(|element| element.label() == Some("Update engine games"))
    });
}

/// Strong Lichess games: the dialog offers Lichess's newest month and says how large it is; the
/// download keeps only the month's game of two 2400s, in a database of its own, which then offers
/// to add a month, the one month it lacks.
#[gpui_kit::test]
fn a_month_of_strong_lichess_games_is_downloaded(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Game database");
    add_games(&mut app, "Lichess games…");
    app.wait_for("the newest month and its size", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("lichess-download")
            .and_then(|button| button.label().map(str::to_string))
            .is_some_and(|label| label.starts_with("Download · ") && label.ends_with(" B"))
    });
    app.click("lichess-download");
    wait_for_listed(
        &mut app,
        "the month's strong game alone",
        &["Strong 2026-10 against Rival, 1-0"],
    );
    app.wait_for_app("its database, named for its floor", |cx| {
        let db = cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx);
        db.databases(cx).iter().any(|info| {
            info.source == kchess_contracts::types::DatabaseSource::Lichess
                && info.name == "Lichess 2400+"
                && info.lichess_rating == Some(2400)
                && info.games == 1
        })
    });
    app.click("database-update-lichess");
    app.wait_for("the month it lacks", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .try_find_by_label("Month")
            .is_some_and(|month| month.value() == Some("September 2026"))
    });
    app.click("lichess-download");
    wait_for_listed(
        &mut app,
        "both months' strong games, newest first",
        &[
            "Strong 2026-10 against Rival, 1-0",
            "Strong 2026-09 against Rival, 1-0",
        ],
    );
    app.click("database-update-lichess");
    app.wait_for("every month in: none to choose", |window, _| {
        use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
        window.try_find_by_label("Month").is_none()
            && window
                .try_find("lichess-download")
                .is_some_and(|button| button.disabled() == Some(true))
    });
}

/// A new search never draws the last search's games: kept until its answer came, they and the
/// pager under them jumped to the new search's size a frame later (seen on CI's slower machines,
/// where the answer took longer than a frame).
#[gpui_kit::test]
fn a_new_search_does_not_draw_the_last_ones_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Game database");
    let _folder = app.drop_file("club.pgn", GAMES.as_bytes());
    wait_for_listed(
        &mut app,
        "every game",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );
    use gpui_kit::AppContext as _;
    let first: Vec<String> = app
        .cx
        .update_window(app.window, |_, window, cx| {
            use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
            let pill = window
                .elements()
                .into_iter()
                .find(|element| element.label() == Some("White won"))
                .and_then(|element| element.path().last().cloned())
                .expect("the White won filter");
            window.click(pill, cx);
            super::draw(window, cx);
            window
                .elements()
                .iter()
                .filter_map(|element| element.label())
                .filter(|label| label.contains(" against ") && !label.starts_with("Actions for "))
                .map(str::to_string)
                .collect()
        })
        .expect("the main window is open");
    assert!(
        first.is_empty() || first == [CARLSEN_GUKESH],
        "the first frame drew {first:?}"
    );
    wait_for_listed(&mut app, "White's win", &[CARLSEN_GUKESH]);
}

/// The databases listed now, by name and games.
fn databases(app: &mut Harness) -> Vec<(String, u64)> {
    app.cx.update(|cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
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

/// A game's menu copies it into a new database or deletes it, and leaves the game unopened;
/// the search's menu saves every game it finds as one PGN file, then deletes them all.
#[gpui_kit::test]
fn games_are_copied_saved_and_deleted_from_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    import_games(&mut app);

    // Smith against Jones, the oldest, into a new database named in the dialog.
    app.click(("database-game-actions", 2usize));
    app.click_label("Copy to database…");
    app.fill_in_dialog("Name", "Club games");
    app.click("target-confirm");
    wait_for_databases(
        &mut app,
        "the copy listed",
        &[("Club games", 1), ("tata", 3)],
    );
    assert_eq!(
        app.cx.update(|cx| crate::shell::current_page(cx)),
        Some(crate::pages::Page::Database),
        "the menu opened no game"
    );
    wait_for_listed(
        &mut app,
        "the games shown still tata's",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES],
    );

    // Every game Carlsen played, saved as one file.
    app.click_label("Player");
    app.type_text("carlsen");
    wait_for_listed(
        &mut app,
        "Carlsen's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );
    assert_eq!(app.find("database-found").label(), Some("All 2 games"));
    app.click("database-found");
    app.click_label("Save as PGN…");
    app.wait_for_save_dialog();
    let folder = tempfile::tempdir().expect("a folder to save in");
    let path = folder.path().join("carlsen.pgn");
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    let started = std::time::Instant::now();
    while !path.exists() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "no file saved"
        );
        app.settle();
    }
    let saved = std::fs::read_to_string(&path).expect("the file");
    assert_eq!(
        saved.matches("[Event \"Tata Steel\"]").count(),
        2,
        "{saved}"
    );

    // Then deleted, after asking: only Smith against Jones is left.
    app.click("database-found");
    app.click_label("Delete these games…");
    app.click_label("Delete");
    wait_for_databases(
        &mut app,
        "Carlsen's games deleted",
        &[("Club games", 1), ("tata", 1)],
    );
    app.click("database-clear");
    wait_for_listed(&mut app, "the game left", &[SMITH_JONES]);

    // And the last one, from its own menu.
    app.click(("database-game-actions", 0usize));
    app.click_label("Delete game");
    app.click_label("Delete");
    wait_for_databases(
        &mut app,
        "every game deleted",
        &[("Club games", 1), ("tata", 0)],
    );
    wait_for_listed(&mut app, "no game", &[]);
}

/// Every game a search finds merged into a new study: its chapter opens on the analysis board
/// with the most played line as the main line, the other as a variation, and each game named
/// where its line ends.
#[gpui_kit::test]
fn games_found_are_merged_into_a_study(cx: &mut gpui_kit::TestAppContext) {
    const RUY: &str = "[White \"Ana\"]\n[Black \"Ben\"]\n[Result \"1-0\"]\n[Date \"2024.03.01\"]\n\n\
        1. e4 e5 2. Nf3 Nc6 { The main line } 1-0\n\n\
        [White \"Carl\"]\n[Black \"Dora\"]\n[Result \"0-1\"]\n[Date \"2024.03.02\"]\n\n\
        1. e4 e5 2. Nf3 Nf6 0-1\n\n\
        [White \"Eve\"]\n[Black \"Ana\"]\n[Result \"1/2-1/2\"]\n[Date \"2024.03.03\"]\n\n\
        1. e4 e5 2. Nf3 Nc6 3. Bb5 1/2-1/2\n";
    let mut app = Harness::start(cx);
    app.open("Game database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("ruy.pgn");
    std::fs::write(&path, RUY).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    wait_for_listed(
        &mut app,
        "every game",
        &[
            "Eve against Ana, 1/2-1/2",
            "Carl against Dora, 0-1",
            "Ana against Ben, 1-0",
        ],
    );

    assert_eq!(app.find("database-found").label(), Some("All 3 games"));
    app.click("database-found");
    app.click_label("Merge into a study…");
    app.fill_in_dialog("Name", "Ruy games");
    app.click("target-confirm");
    app.wait_for_page(crate::pages::Page::Analysis);
    // 2... Nc6, played twice, is the main line on to 3. Bb5; 2... Nf6 its variation.
    app.find("tree-e2e4 e7e5 g1f3 b8c6 f1b5");
    app.find("tree-e2e4 e7e5 g1f3 g8f6");
    let (name, pgn) = app.cx.update(|cx| {
        let page = crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board");
        let study = page.read(cx).study_id().to_string();
        let name = cx
            .global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .study(&study)
            .map(|study| study.name.clone());
        (name, page.read(cx).pgn())
    });
    assert_eq!(name.as_deref(), Some("Ruy games"));
    assert!(
        pgn.contains("2. Nf3 Nc6 { The main line } { Ana \u{2013} Ben, 1-0, 2024 } ( 2... Nf6"),
        "{pgn}"
    );
    assert!(
        pgn.contains("3. Bb5 { Eve \u{2013} Ana, 1/2-1/2, 2024 }"),
        "{pgn}"
    );
}

/// A game opened from a database and changed on the board is saved back in its place, or as a
/// new game in another database.
#[gpui_kit::test]
fn the_board_saves_its_game_to_a_database(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    import_games(&mut app);
    app.click_label(SMITH_JONES);
    app.wait_for_page(crate::pages::Page::Analysis);
    // A move of its own at the start: a variation 1. e4 beside 1. d4.
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("e4");
    app.press("enter");
    app.find("tree-e2e4");

    // The new game is added first and the old one removed after: three games again, once the
    // database has changed. Three alone was true before the save, so the games were once read
    // between the two, four of them (2026-11-25).
    let changed_at = |app: &mut Harness| {
        app.cx.update(|cx| {
            cx.global::<kchess_ui_board::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .map(|info| (info.games, info.updated_at))
                .collect::<Vec<_>>()
        })
    };
    let before = changed_at(&mut app);
    app.click("study-actions");
    app.click_label("Save changes to tata");
    let started = std::time::Instant::now();
    loop {
        let now = changed_at(&mut app);
        if now.len() == 1 && now[0].0 == 3 && now != before {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "the game replaced: {now:?}"
        );
        app.settle();
    }
    let pgn = |app: &mut Harness, database: &str| -> Vec<String> {
        let id = app.cx.update(|cx| {
            cx.global::<kchess_ui_board::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .find(|info| info.name == database)
                .map(|info| info.id.clone())
                .expect("the database")
        });
        let page = app.request(kchess_contracts::calls::GameDbGames {
            query: kchess_contracts::types::GameDbQuery {
                database: id.clone(),
                player: Some("smith".into()),
                limit: 20,
                ..Default::default()
            },
        });
        page.games
            .iter()
            .map(|game| {
                app.request(kchess_contracts::calls::GameDbGame {
                    database: kchess_contracts::check::DatabaseId(id.clone()),
                    game: kchess_contracts::check::GameDbGameId(game.id),
                })
            })
            .collect()
    };
    let changed = pgn(&mut app, "tata");
    assert_eq!(changed.len(), 1, "replaced, not added: {changed:?}");
    assert!(
        changed[0].contains("1. d4 ( 1. e4 ) 1... d5"),
        "{}",
        changed[0]
    );

    // Saved again, into a new database; Save changes then means that one.
    app.click("study-actions");
    app.click_label("Save to database…");
    // The game's own database is offered first; the one above it is a new database.
    app.click_label("Database");
    app.press("up");
    app.press("enter");
    app.fill_in_dialog("Name", "Prepared");
    app.click("target-confirm");
    wait_for_databases(&mut app, "a new database", &[("Prepared", 1), ("tata", 3)]);
    app.click("study-actions");
    app.wait_for("Save changes to the new one", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .try_find_by_label("Save changes to Prepared")
            .is_some()
    });
}

/// A save that ends after another game took the board leaves that game alone: it once became
/// the saved game, and its Save changes then wrote over it.
#[gpui_kit::test]
fn a_save_that_ends_after_another_game_opened_leaves_it_unlinked(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = Harness::start(cx);
    import_games(&mut app);
    app.click_label(SMITH_JONES);
    app.wait_for_page(crate::pages::Page::Analysis);
    let before = app.cx.update(|cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)[0]
            .updated_at
    });
    app.with_window(|window, cx| {
        let analysis =
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).expect("Analysis");
        let game = analysis
            .read(cx)
            .database_game()
            .cloned()
            .expect("from tata");
        kchess_page_analysis::save_game(
            &analysis,
            Some(game.database),
            None,
            Some(game.game),
            window,
            cx,
        );
        // Another game takes the board before the save ends.
        analysis.update(cx, |analysis, cx| {
            analysis.load_line(&["e2e4".to_string()], cx);
        });
    });
    app.wait_for("the save", |_, cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)[0]
            .updated_at
            != before
    });
    app.settle();
    app.with_window(|_, cx| {
        let analysis =
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).expect("Analysis");
        assert_eq!(analysis.read(cx).database_game(), None);
    });
}

/// A game opened from a database marks its novelty: Eve's 3...Nf6 left the other games, one of
/// which reached the position and played 3...a6; another reached 2...Nc6 by other moves. The game
/// itself, which the database holds, does not count against it.
#[gpui_kit::test]
fn the_board_marks_where_its_game_left_the_databases(cx: &mut gpui_kit::TestAppContext) {
    const RUY: &str = "[White \"Ana\"]\n[Black \"Ben\"]\n[Result \"1-0\"]\n\n\
        1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 1-0\n\n\
        [White \"Carl\"]\n[Black \"Dora\"]\n[Result \"0-1\"]\n\n\
        1. Nf3 Nc6 2. e4 e5 3. d4 exd4 0-1\n\n\
        [White \"Eve\"]\n[Black \"Finn\"]\n[Result \"1/2-1/2\"]\n\n\
        1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 1/2-1/2\n";
    let mut app = Harness::start(cx);
    app.open("Game database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("ruy.pgn");
    std::fs::write(&path, RUY).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    app.click_label("Eve against Finn, 1/2-1/2");
    app.wait_for_page(crate::pages::Page::Analysis);
    let novelty = "e2e4 e7e5 g1f3 b8c6 f1b5 g8f6";
    let mark = app.find(format!("novelty-{novelty}"));
    assert_eq!(
        mark.label(),
        Some("Novelty: new to your databases. 1 game reached this position and played a6 (1)")
    );
    assert_eq!(
        app.find(format!("tree-{novelty}")).label(),
        Some("Nf6, novelty")
    );
    // Nothing before it is new: 1. e4 and 3. Bb5 were played, 2...Nc6 by transposition too.
    for known in ["e2e4", "e2e4 e7e5 g1f3 b8c6", "e2e4 e7e5 g1f3 b8c6 f1b5"] {
        assert!(!app.shows(format!("novelty-{known}")), "{known}");
    }
    // The board shows the N over f6 while it shows the move, and not on the move before.
    let badge = |app: &mut Harness| {
        app.with_window(|_, cx| {
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
                .and_then(|page| page.read(cx).board_badge(cx))
                .map(|badge| (badge.square, badge.glyph))
        })
    };
    app.click(format!("tree-{novelty}"));
    assert_eq!(badge(&mut app), Some((shakmaty::Square::F6, "N")));
    app.click("tree-e2e4 e7e5 g1f3 b8c6 f1b5");
    assert_eq!(badge(&mut app), None);
}

/// Tidy up removes the games imported twice, after asking, and merges one player's spellings
/// into the name chosen to keep, which the games then list.
#[gpui_kit::test]
fn a_database_is_tidied_of_copies_and_spellings(cx: &mut gpui_kit::TestAppContext) {
    const TWICE: &str = "[White \"Carlsen, Magnus\"]\n[Black \"Ding, Liren\"]\n\
        [Date \"2024.01.02\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n\
        [White \"Carlsen, Magnus\"]\n[Black \"Ding, Liren\"]\n\
        [Date \"2024.01.02\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n\
        [White \"Carlsen, M\"]\n[Black \"Ding, Liren\"]\n\
        [Date \"2023.01.02\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1\n";
    let mut app = Harness::start(cx);
    app.open("Game database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("tidy.pgn");
    std::fs::write(&path, TWICE).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    wait_for_databases(&mut app, "the games in", &[("tidy", 3)]);

    app.click("database-tidy");
    app.click_label("Remove duplicate games…");
    app.click_label("Remove");
    wait_for_databases(&mut app, "the copy removed", &[("tidy", 2)]);

    app.click("database-tidy");
    app.click_label("Merge player names…");
    app.find("names-merge-all");
    app.click_label("Carlsen, M");
    app.click_label("Merge into Carlsen, M");
    app.wait_gone(("names-merge", 0usize));
    app.click("names-done");
    wait_for_listed(
        &mut app,
        "both games under the name kept",
        &[
            "Carlsen, M against Ding, Liren, 1-0",
            "Carlsen, M against Ding, Liren, 0-1",
        ],
    );
}

/// A game's menu opens a report on either player: their games and years, how they did with each
/// colour and in which openings, and their best wins, one of which opens on the board. Show
/// games lists all their games.
#[gpui_kit::test]
fn a_player_s_report_reads_their_games_at_a_glance(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    import_games(&mut app);
    app.click(("database-game-actions", 1usize));
    app.click_label("About Carlsen, Magnus");
    assert_eq!(
        app.find("report-summary").label(),
        Some("2 games · 2024 · Rated 2830")
    );
    assert_eq!(app.find("report-white").label(), Some("As White: 1 game"));
    assert_eq!(app.find("report-black").label(), Some("As Black: 1 game"));
    assert_eq!(
        app.find(("report-white", 0usize)).label(),
        Some("1. e4 e5, 1 game, Won 1 · Drawn 0 · Lost 0 · 100%")
    );
    assert_eq!(
        app.find(("report-black", 0usize)).label(),
        Some("1. Nf3 Nc6, 1 game, Won 0 · Drawn 1 · Lost 0 · 50%")
    );
    app.click_label("Won against Gukesh D");
    app.wait_for_page(crate::pages::Page::Analysis);

    app.open("Game database");
    app.click(("database-game-actions", 0usize));
    app.click_label("About Gukesh D");
    app.click("report-games");
    wait_for_listed(
        &mut app,
        "Gukesh's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );
}

/// A game's menu opens its event's table: the standings by points, with each player's record,
/// tiebreak and performance, and the crosstable, whose result opens its game and whose player
/// opens their report.
#[gpui_kit::test]
fn an_event_s_table_reads_its_standings(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    import_games(&mut app);
    app.click(("database-game-actions", 1usize));
    app.click_label("Event table");
    assert_eq!(
        app.find("event-summary").label(),
        Some("2024.01.20–2024.01.21 · 2 games · 2 players")
    );
    assert_eq!(
        app.find(("event-player", 0usize)).label(),
        Some("1. Carlsen, Magnus, 1½ points, won 1, drew 1, lost 0")
    );
    assert_eq!(
        app.find(("event-player", 1usize)).label(),
        Some("2. Gukesh D, ½ points, won 0, drew 1, lost 1")
    );
    app.click_label("Carlsen, Magnus against Gukesh D: 1");
    app.wait_for_page(crate::pages::Page::Analysis);

    app.open("Game database");
    app.click(("database-game-actions", 0usize));
    app.click_label("Event table");
    app.click(("event-player", 1usize));
    assert_eq!(
        app.find("report-summary").label(),
        Some("2 games · 2024 · Rated 2725")
    );
}

/// A game's menu → Guess the move opens it on Practice's Guess the move, as the side that won:
/// Jones won with Black, so White's first move is played for Black to answer.
#[gpui_kit::test]
fn a_database_game_is_guessed_through_on_practice(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    import_games(&mut app);
    app.click(("database-game-actions", 2usize));
    app.click_label("Guess the move");
    app.wait_for_page(crate::pages::Page::Practice);
    assert_eq!(
        app.find(super::tab(
            "practice-tabs",
            crate::pages::practice::Tab::Guess
        ))
        .selected(),
        Some(true)
    );
    app.wait_for_moves(&["d4"]);
}

/// More → Opening report on the board: the position's games through the databases, its main
/// lines, one played onto the board, and its strongest games, one opened.
#[gpui_kit::test]
fn the_board_reports_on_its_opening(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    let mut app = Harness::start(cx);
    import_games(&mut app);
    app.click_label(SMITH_JONES);
    app.wait_for_page(crate::pages::Page::Analysis);
    let page = app.with_window(|_, cx| crate::shell::view::<AnalysisPage>(cx).expect("the page"));
    app.cx
        .update(|cx| page.update(cx, |page, cx| page.go_to_start(cx)));
    app.click("analysis-more");
    app.click_label("Opening report");
    assert_eq!(app.find("opening-games").label(), Some("3 games"));
    let lines: Vec<String> = (0..3usize)
        .map(|index| {
            app.find(("opening-line", index))
                .label()
                .expect("a line")
                .to_string()
        })
        .collect();
    let mut sorted = lines.clone();
    sorted.sort();
    assert_eq!(sorted, ["Play 1. Nf3", "Play 1. d4", "Play 1. e4"]);
    // The rated games, the strongest first: Smith against Jones has no ratings.
    assert_eq!(
        app.find(("opening-best", 0usize)).label(),
        Some(CARLSEN_GUKESH)
    );
    assert!(!app.shows(("opening-best", 2usize)));

    app.click_label("Play 1. e4");
    app.find("tree-e2e4");
    app.click("analysis-more");
    app.click_label("Opening report");
    app.click(("opening-best", 0usize));
    // The board's game has a move of its own now: it asks before the game replaces it.
    app.click_label("Replace");
    app.find("tree-e2e4 e7e5 g1f3 b8c6 f1b5 g8f6");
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

/// More filters finds games by their length, their time control, a material balance they reach,
/// a pawn structure and pieces on squares they keep, each with the others, and Clear filters
/// clears them too.
#[gpui_kit::test]
fn more_filters_find_games_by_length_speed_material_structure_and_pieces(
    cx: &mut gpui_kit::TestAppContext,
) {
    const CARLSBAD: &str = "Carlsbad against A, 1/2-1/2";
    const ISOLATED: &str = "Isolated against B, 1-0";
    const ENDING: &str = "Ending against C, 1/2-1/2";
    let mut app = Harness::start(cx);
    app.open("Game database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("shaped.pgn");
    std::fs::write(&path, SHAPED).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    wait_for_listed(&mut app, "every game", &[CARLSBAD, ISOLATED, ENDING]);
    assert!(!app.shows("database-more-filters"));

    app.click("database-more");
    app.click_label("Min moves");
    app.type_text("10");
    wait_for_listed(&mut app, "the long games", &[CARLSBAD, ISOLATED]);
    // Down from Any speed past UltraBullet and Bullet.
    choose(&mut app, "Time control", 3);
    wait_for_listed(&mut app, "the long blitz game", &[ISOLATED]);

    app.click("database-clear");
    wait_for_listed(&mut app, "every game again", &[CARLSBAD, ISOLATED, ENDING]);
    app.click_label("Material");
    app.type_text("R vs B");
    wait_for_listed(&mut app, "the rook against bishop ending", &[ENDING]);

    app.click("database-clear");
    // Down from Any structure past the isolated queen pawn and hanging pawns.
    choose(&mut app, "Pawn structure", 3);
    wait_for_listed(&mut app, "the Carlsbad game", &[CARLSBAD]);

    app.click("database-clear");
    wait_for_listed(
        &mut app,
        "every game once more",
        &[CARLSBAD, ISOLATED, ENDING],
    );
    app.click_label("Pieces");
    // Half typed, the pieces filter nothing yet.
    app.type_text("N");
    wait_for_listed(
        &mut app,
        "every game while typing",
        &[CARLSBAD, ISOLATED, ENDING],
    );
    app.type_text("a4");
    wait_for_listed(&mut app, "the game with a knight kept on a4", &[ISOLATED]);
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

/// Practice → Repertoire with nothing to drill: From games → Your games as White makes a study
/// of your games with White, your most played move each time and the replies that came twice
/// (1...e5 and 1...c5, not 1...e6), and drills it.
#[gpui_kit::test]
fn a_repertoire_is_made_from_your_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    save_your_games(
        &mut app,
        &[
            ("a", &["e2e4", "e7e5", "g1f3"], "1-0"),
            ("b", &["e2e4", "e7e5", "g1f3"], "0-1"),
            ("c", &["e2e4", "e7e5", "b1c3"], "1-0"),
            ("d", &["e2e4", "c7c5", "g1f3"], "1/2-1/2"),
            ("e", &["e2e4", "c7c5", "g1f3"], "1-0"),
            ("f", &["e2e4", "e7e6", "d2d4"], "1-0"),
        ],
    );
    app.open("Practice");
    super::practice::tab(&mut app, crate::pages::practice::Tab::Openings);
    app.click("repertoire-from-games");
    app.click_label("Your games as White");
    app.wait_for("the study, drilled", |_, cx| {
        let studies = cx.global::<crate::studies::StudyHandle>().0.read(cx);
        let Some(study) = studies
            .items()
            .iter()
            .find(|study| study.name == "Your games as White")
        else {
            return false;
        };
        study
            .chapters
            .first()
            .is_some_and(|chapter| chapter.pgn.contains("1. e4 e5 ( 1... c5 2. Nf3 ) 2. Nf3 *"))
            && crate::prefs::get(cx)
                .repertoire_study
                .clone()
                .unwrap_or_default()
                == study.id
    });
    // Drilled with White.
    assert_eq!(
        app.find(("repertoire-color", 0usize)).selected(),
        Some(true)
    );
}

/// Practice → Repertoire → Check → Against your games: your games with White, followed through
/// a White repertoire; the two that left it with 2. Nc3, where it plays 2. Nf3, are listed with
/// how they went, open on the analysis board, and can join the repertoire.
#[gpui_kit::test]
fn a_repertoire_is_checked_against_your_games(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    save_your_games(
        &mut app,
        &[
            ("a", &["e2e4", "e7e5", "b1c3"], "1-0"),
            ("b", &["e2e4", "e7e5", "b1c3"], "1/2-1/2"),
            ("c", &["e2e4", "c7c5", "g1f3"], "1-0"),
        ],
    );

    let id = train_repertoire(&mut app, "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *", "white");
    app.click("repertoire-check");
    app.click_label("Against your games");
    assert_eq!(
        app.find("repertoire-games-summary").label(),
        Some("3 games as White · 3 in the repertoire · 2 left it")
    );
    assert_eq!(
        app.find(("repertoire-games-move", 0usize)).label(),
        Some(
            "1. e4 e5 2. Nc3: You played it in 2 games · You scored 75% · Repertoire: Nf3 · \
             Last\u{a0}2025.10.22"
        )
    );
    assert!(!app.shows(("repertoire-games-move", 1usize)));
    app.click(("repertoire-games-move", 0usize));
    app.wait_for_page(crate::pages::Page::Analysis);
    app.find("tree-e2e4 e7e5 b1c3");

    // Added to the repertoire: the study's chapter on the board, with 2. Nc3 beside 2. Nf3.
    app.open("Practice");
    app.click("repertoire-check");
    app.click_label("Against your games");
    app.click(("repertoire-games-add", 0usize));
    // The board still has the line opened before, not saved anywhere: it asks first.
    app.click_label("Replace");
    app.wait_for_page(crate::pages::Page::Analysis);
    app.find("tree-e2e4 e7e5 b1c3");
    let page = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).expect("the page")
    });
    assert_eq!(app.cx.update(|cx| page.read(cx).study_id().to_string()), id);
    wait_for_chapter(&mut app, &id, "2. Nf3 ( 2. Nc3 )");
}

/// Practice → Repertoire → Check → Against Scouted_Player: their games with White, downloaded to
/// prepare against them, followed through a Black repertoire. Their 2. Nf3, which it has no
/// answer to, comes first and can join it; their 1. e4, which it is ready for, has nothing to add.
#[gpui_kit::test]
fn a_repertoire_is_checked_against_an_opponent(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::SCOUTED;
    let mut app = Harness::start(cx);
    app.open("Game database");
    add_games(&mut app, "Player's games…");
    app.fill_in_dialog("Username", SCOUTED);
    app.click("player-download");
    wait_for_listed(
        &mut app,
        "their games",
        &[
            "Rival against Scouted_Player, 0-1",
            "Scouted_Player against Rival, 1-0",
        ],
    );

    let id = train_repertoire(&mut app, "1. e4 c5 2. Nc3 d6 *", "black");
    app.click("repertoire-check");
    app.click_label("Against Scouted_Player");
    assert_eq!(
        app.find("repertoire-games-summary").label(),
        Some("1 game as White · 1 in the repertoire · 1 move without an answer")
    );
    assert_eq!(
        app.find(("repertoire-games-move", 0usize)).label(),
        Some(
            "1. e4 c5 2. Nf3: Scouted_Player played it in 1 game · Scouted_Player scored 100% · \
             No answer in the repertoire · Last\u{a0}2026.11.02"
        )
    );
    assert_eq!(
        app.find(("repertoire-games-move", 1usize)).label(),
        Some(
            "1. e4: Scouted_Player played it in 1 game · Scouted_Player scored 100% · \
             Last\u{a0}2026.11.02"
        )
    );
    assert!(!app.shows(("repertoire-games-add", 1usize)));

    app.click(("repertoire-games-add", 0usize));
    app.wait_for_page(crate::pages::Page::Analysis);
    app.find("tree-e2e4 c7c5 g1f3");
    wait_for_chapter(&mut app, &id, "2. Nc3 ( 2. Nf3 )");
}

/// Practice → Repertoire → Check → Against databases checks a study's lines against the game
/// databases: Black's 1...c5 is played in 1 of 21 games, so it is listed to look at, and 1...e5,
/// played instead, can join the repertoire.
#[gpui_kit::test]
fn a_repertoire_is_checked_against_the_databases(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let game = |moves: &str| format!("[Result \"1-0\"]\n\n{moves} 1-0\n\n");
    let pgn = [game("1. e4 e5").repeat(20), game("1. e4 c5")].concat();
    app.open("Game database");
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("club.pgn");
    std::fs::write(&path, pgn).expect("the file");
    app.click("gamedb-import");
    app.wait_for_open_dialog();
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![path]));
    wait_for_databases(&mut app, "the games in", &[("club", 21)]);

    let id = train_repertoire(&mut app, "1. e4 c5 *", "black");
    app.click("repertoire-check");
    app.click_label("Against databases");
    assert_eq!(
        app.find("repertoire-check-summary").label(),
        Some("1 move checked · 1 to look at")
    );
    assert_eq!(
        app.find(("repertoire-check-move", 0usize)).label(),
        Some("1. e4 c5: 5% of 21 games · most played e5 (95%)")
    );
    // 1...e5, the move played instead, joins the repertoire.
    app.click(("repertoire-check-add", 0usize));
    app.wait_for_page(crate::pages::Page::Analysis);
    app.find("tree-e2e4 e7e5");
    wait_for_chapter(&mut app, &id, "1. e4 c5 ( 1... e5 )");
}

/// Insights → Your pawn structures: the synced game where you kept an isolated queen pawn is its
/// line, which opens Your games on the Database page searched for your games with that
/// structure; the game your opponent had it in is Their pawn structures', and the game where
/// it went at once is neither's.
#[gpui_kit::test]
fn an_insights_structure_opens_its_games(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::set_up;
    use crate::pages::insights::InsightsPage;
    const ISOLATED: &str = "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
    const TRADED: &str = "r1bq1rk1/pp2bppp/2n2n2/4p3/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
    let mut app = Harness::start(cx);
    let _lichess = app.connect_with("Isolani", false, |session| {
        session.synced = vec![
            set_up(
                "Yours001",
                "Isolani",
                true,
                ISOLATED,
                "Re1 Nb4 Bb1 b6",
                Some("white"),
            ),
            set_up(
                "Theirs01",
                "Isolani",
                false,
                ISOLATED,
                "Re1 Nb4 Bb1 b6",
                None,
            ),
            set_up(
                "Traded01",
                "Isolani",
                true,
                TRADED,
                "dxe5 Nxe5 Nxe5 Qd4 Re1",
                Some("black"),
            ),
        ];
    });
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    app.open("Insights");
    app.wait_for("the synced games' report", |_, cx| {
        crate::shell::view::<InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.settled() && page.report_total() == Some(3.)
        })
    });
    assert_eq!(
        app.find(("insights-structure-yours", 0usize)).label(),
        Some("Isolated queen pawn")
    );
    assert_eq!(
        app.find(("insights-structure-theirs", 0usize)).label(),
        Some("Isolated queen pawn")
    );
    let more = app.with_window(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find(("insights-structure-yours", 1usize))
            .is_some()
    });
    assert!(!more, "the traded pawn is no structure");
    app.click(("insights-structure-yours", 0usize));
    app.wait_for_page(crate::pages::Page::Database);
    wait_for_listed(
        &mut app,
        "Isolani's games with an isolated queen pawn",
        &["Isolani against Bob, 1-0", "Bob against Isolani, 1/2-1/2"],
    );
    app.wait_for("the structure as the filter", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .try_find_by_label("Pawn structure")
            .is_some_and(|select| select.value() == Some("Isolated queen pawn"))
    });
}

/// Insights → a downloaded player: once Scouted_Player's games are downloaded on the Database
/// page, Insights offers them beside the account, and their report is of their games: their
/// record, their time use from the clocks Lichess sent and their accuracy from the evals of the
/// game it analysed. Choosing the account again shows the account's report.
#[gpui_kit::test]
fn insights_show_a_downloaded_players_games(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::SCOUTED;
    use crate::pages::insights::InsightsPage;
    let (mut app, _lichess) = Harness::signed_in_showcase(cx);
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    app.open("Insights");
    let settled = |cx: &gpui_kit::App, account: &str| {
        crate::shell::view::<InsightsPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.settled()
                && page
                    .report()
                    .is_some_and(|report| report.account == account && report.total > 0)
        })
    };
    app.wait_for("the account's report", |_, cx| {
        settled(cx, "Showcase") && !crate::accounts::handle(cx).read(cx).working()
    });
    let page = app
        .cx
        .update(|cx| crate::shell::view::<InsightsPage>(cx))
        .expect("the Insights page");
    let own = app.cx.update(|cx| page.read(cx).report_total());

    app.open("Game database");
    add_games(&mut app, "Player's games…");
    app.fill_in_dialog("Username", SCOUTED);
    app.click("player-download");
    wait_for_listed(
        &mut app,
        "their games",
        &[
            "Rival against Scouted_Player, 0-1",
            "Scouted_Player against Rival, 1-0",
        ],
    );

    app.open("Insights");
    // The player follows the one account.
    choose(&mut app, "Account", 1);
    app.wait_for("their report", |_, cx| settled(cx, SCOUTED));
    app.cx.update(|cx| {
        let page = page.read(cx);
        let report = page.report().expect("their report");
        assert_eq!(report.total, 2);
        assert_eq!((report.record.win, report.record.loss), (2, 0));
        assert_eq!(report.by_color.black.win, 1);
        let time = report.time_use.as_ref().expect("their time use");
        assert_eq!(time.games, 2);
        let accuracy = report.accuracy.as_ref().expect("their accuracy");
        assert_eq!(accuracy.games, 1);
    });
    // Drawn below the fold, as e2e::history checks it.
    app.wait_for("their time use", |window, _| {
        window
            .try_find(gpui_kit::ElementId::from("insights-time-use"))
            .is_some()
    });

    app.click_label("Account");
    app.press("up");
    app.press("enter");
    app.wait_for("the account's report again", |_, cx| {
        settled(cx, "Showcase")
    });
    assert_eq!(app.cx.update(|cx| page.read(cx).report_total()), own);
}

/// Choose `label` from the Database page's Add games menu.
pub(super) fn add_games(app: &mut Harness, label: &str) {
    app.click("database-add");
    app.click_label(label);
}

/// Typing a filter used to send a search at each key, every one run to its end in the core:
/// in a database of millions of games, the first letter's alone took seconds, and the last
/// one's answer waited behind them all. Now the page searches once typing settles; a search
/// it replaces before its answer is dropped, which stops it in the core; and a year half typed,
/// which filters nothing, does not send the same search again.
#[gpui_kit::test]
fn typing_a_filter_searches_once_it_settles(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls::GameDbGames;
    let settle = kchess_ui_board::player_search::SEARCH_WAIT;
    let mut app = Harness::start(cx);
    import_games(&mut app);

    let held = app.hold_answers::<GameDbGames>();
    app.click_label("Player");
    for letter in ["c", "a", "r", "l"] {
        app.type_text(letter);
    }
    assert_eq!(held.held(), 0, "a search sent while typing");
    app.cx.executor().advance_clock(settle);
    app.cx.run_until_parked();
    assert_eq!(held.held(), 1, "one search once typing settled");

    // Typed on before its answer came: the search it replaces is dropped.
    app.type_text("sen");
    app.cx.executor().advance_clock(settle);
    app.cx.run_until_parked();
    app.wait_for("only the latest search waiting", |_, _| held.held() == 1);
    held.release();
    wait_for_listed(
        &mut app,
        "Carlsen's games",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );

    let held = app.hold_answers::<GameDbGames>();
    app.click_label("From year");
    app.type_text("20");
    app.cx.executor().advance_clock(settle);
    app.cx.run_until_parked();
    assert_eq!(
        held.held(),
        0,
        "the same search sent again for a year half typed"
    );
    app.type_text("24");
    app.cx.executor().advance_clock(settle);
    app.cx.run_until_parked();
    assert_eq!(held.held(), 1, "the year's search");
    held.release();
    wait_for_listed(
        &mut app,
        "Carlsen's games in 2024",
        &[GUKESH_CARLSEN, CARLSEN_GUKESH],
    );
}
