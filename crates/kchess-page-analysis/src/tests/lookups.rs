//! What the board looks up in the game databases on this computer: the main line's novelty,
//! marked N, and the opening report on the position shown, whose lines play onto the board and
//! whose games open on it, to be saved back to their database.

use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{
    DatabaseInfo, DatabaseSource, GameDbFoundGame, GameDbNovelty, GameDbOpeningLine,
    GameDbOpeningReport, GameDbRow, GameDbSaved, GameDbStatus, GameResult, NoveltyMove,
    ProfileArea,
};

use super::{Board, GAME, open_board};

fn tata() -> DatabaseInfo {
    DatabaseInfo {
        id: "tata".into(),
        name: "Tata Steel".into(),
        source: DatabaseSource::Imported,
        games: 3,
        bytes: 3072,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

/// The board over a core with Tata Steel's games; `script` says what else it answers.
fn with_databases(
    cx: &mut gpui_kit::TestAppContext,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Board {
    let mut board = open_board(cx, Default::default(), |core| {
        core.answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![tata()],
            busy: false,
        });
        script(core);
    });
    let core = board.script.clone();
    board.in_window(move |_, cx| core.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    board
}

fn moved(san: &str, uci: &str, games: u64) -> NoveltyMove {
    NoveltyMove {
        san: san.into(),
        uci: uci.into(),
        games,
    }
}

/// Once the main line settles, its novelty is looked up in the databases: the move no game
/// played is named a novelty in the list, and the board marks it N while it shows it.
#[gpui_kit::test]
fn the_novelty_is_looked_up_and_marked(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbNovelty>(GameDbNovelty {
            ply: Some(2),
            games: 12,
            played: vec![moved("Nc3", "b1c3", 9), moved("Bc4", "f1c4", 3)],
        });
    });
    board.load(&format!("[White \"Ann\"]\n[Black \"?\"]\n\n{GAME}"));
    assert_eq!(
        board.script.count::<calls::GameDbNovelty>(),
        0,
        "not while it settles"
    );
    board.wait(Duration::from_secs(1));
    let asked = board.script.calls::<calls::GameDbNovelty>();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(
        asked[0][1],
        serde_json::json!(["e2e4", "e7e5", "g1f3", "b8c6"])
    );
    assert_eq!(asked[0][2], "Ann", "the players named");
    assert!(asked[0][3].is_null(), "an unknown player is not");
    assert!(board.shows_label("Nf3, novelty"), "{:?}", board.labels());
    board.click("analysis-end");
    board.click("analysis-back");
    let badge = board.read_with(|page, cx| page.board_badge(cx));
    assert_eq!(badge.map(|badge| badge.glyph), Some("N"));
    // The same line is not looked up again.
    board.wait(Duration::from_secs(1));
    assert_eq!(board.script.count::<calls::GameDbNovelty>(), 1);
}

/// While a live game holds engine help back no novelty is shown, and none is looked up without
/// a database.
#[gpui_kit::test]
fn the_novelty_waits_for_engine_help_and_databases(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::live_game::Pause;
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbNovelty>(GameDbNovelty {
            ply: Some(0),
            games: 0,
            played: Vec::new(),
        });
    });
    board.pause(Some(Pause::LiveGame));
    board.load(GAME);
    board.wait(Duration::from_secs(1));
    assert_eq!(board.script.count::<calls::GameDbNovelty>(), 0);
    board.pause(None);
    board.wait(Duration::from_secs(1));
    assert_eq!(
        board.script.count::<calls::GameDbNovelty>(),
        1,
        "asked once lent"
    );
    assert!(board.shows_label("e4, novelty"));
    board.pause(Some(Pause::LiveGame));
    assert!(!board.shows_label("e4, novelty"), "hidden again");

    let mut bare = open_board(cx, Default::default(), |_| {});
    bare.load(GAME);
    bare.wait(Duration::from_secs(1));
    assert_eq!(
        bare.script.count::<calls::GameDbNovelty>(),
        0,
        "no database"
    );
}

fn report() -> GameDbOpeningReport {
    GameDbOpeningReport {
        white: 5,
        draws: 4,
        black: 3,
        lines: vec![GameDbOpeningLine {
            moves: vec![
                moved("e4", "e2e4", 8),
                moved("c5", "c7c5", 6),
                moved("Nf3", "g1f3", 5),
            ],
            white: 3,
            draws: 2,
            black: 1,
        }],
        best: vec![GameDbFoundGame {
            database: "tata".into(),
            game: GameDbRow {
                id: 7,
                white: "Carlsen, Magnus".into(),
                black: "Gukesh D".into(),
                white_elo: Some(2830),
                black_elo: Some(2794),
                result: GameResult::WhiteWins,
                event: Some("Tata Steel".into()),
                site: None,
                date: Some("2024.01.20".into()),
                round: None,
                eco: None,
                opening: None,
                plies: 4,
            },
        }],
    }
}

/// More → Opening report reads the position's games: how many, its main lines, each played onto
/// the board when chosen.
#[gpui_kit::test]
fn the_opening_report_plays_its_lines(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(report());
    });
    board.more("Opening report");
    assert!(board.dialog_open());
    let asked = board.script.calls::<calls::GameDbOpeningReport>();
    assert_eq!(asked, [vec![serde_json::json!(crate::game::STANDARD_FEN)]]);
    assert_eq!(board.label("opening-games").as_deref(), Some("12 games"));
    assert!(
        board.shows_label("Play 1. e4 c5 2. Nf3"),
        "{:?}",
        board.labels()
    );
    board.click(("opening-line", 0usize));
    board.after_animations();
    assert!(!board.dialog_open());
    assert_eq!(board.san(), "Nf3", "the line played to its end");
    assert!(board.pgn().contains("1. e4 c5 2. Nf3"), "{}", board.pgn());
}

/// A game of the report opens on the board as that database's game, which Save changes then
/// puts back in its place.
#[gpui_kit::test]
fn a_reported_game_opens_and_is_saved_back(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(report())
            .answer::<calls::GameDbGame>(
                "[White \"Carlsen, Magnus\"]\n[Black \"Gukesh D\"]\n\n1. e4 c5 2. Nf3 d6 1-0"
                    .into(),
            )
            .answer::<calls::GameDbReplaceGame>(GameDbSaved {
                database: tata(),
                game: 8,
            });
    });
    board.more("Opening report");
    board.click_label("Carlsen, Magnus against Gukesh D, 1-0");
    board.after_animations();
    let read = board.script.calls::<calls::GameDbGame>();
    assert_eq!(
        read,
        [vec![serde_json::json!("tata"), serde_json::json!(7)]]
    );
    assert!(board.pgn().contains("d6"), "{}", board.pgn());
    let from = board.read(|page| page.database_game().cloned());
    assert_eq!(
        from.map(|game| (game.database, game.game)),
        Some(("tata".into(), 7))
    );

    board.click("analysis-end");
    board.drag_square("d2", "d4", true);
    board.click("study-actions");
    board.click_label("Save changes to Tata Steel");
    board.after_animations();
    let replaced = board.script.calls::<calls::GameDbReplaceGame>();
    assert_eq!(replaced.len(), 1, "{replaced:?}");
    assert_eq!(replaced[0][0], "tata");
    assert_eq!(replaced[0][1], 7);
    assert!(
        replaced[0][2]
            .as_str()
            .is_some_and(|pgn| pgn.contains("d4"))
    );
    let now = board.read(|page| page.database_game().cloned());
    assert_eq!(
        now.map(|game| game.game),
        Some(8),
        "the game saved in its place"
    );
}

/// A position no game reached says so, and a report the core could not read says why; nothing
/// is offered to play.
#[gpui_kit::test]
fn an_empty_or_failed_report_offers_nothing(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(GameDbOpeningReport::default());
    });
    board.more("Opening report");
    assert!(board.dialog_open());
    assert!(!board.shows("opening-games"));
    assert!(!board.shows(("opening-line", 0usize)));
    board.press("escape");
    board.after_animations();
    board
        .script
        .fail::<calls::GameDbOpeningReport>("The database is locked");
    board.more("Opening report");
    assert!(board.dialog_open());
    assert!(!board.shows("opening-games"));
}

/// Without a game database the More menu offers no opening report.
#[gpui_kit::test]
fn without_databases_there_is_no_opening_report(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |_| {});
    board.click("analysis-more");
    assert!(board.shows_label("Copy FEN"), "the menu is open");
    assert!(!board.shows_label("Opening report"));
    assert!(!board.shows_label("Games with this position"));
}

/// Save to database asks which database, then adds the board's game to it; the board's game is
/// that database's game from then on, and a save the core refuses is said so.
#[gpui_kit::test]
fn the_game_is_saved_to_a_database(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbAddGames>(GameDbSaved {
            database: tata(),
            game: 4,
        });
    });
    board.load(GAME);
    board.click("study-actions");
    board.click_label("Save to database…");
    assert!(board.dialog_open());
    board.click("target-confirm");
    board.after_animations();
    let added = board.script.calls::<calls::GameDbAddGames>();
    assert_eq!(added.len(), 1, "{added:?}");
    assert!(
        added[0][0]
            .as_str()
            .is_some_and(|pgn| pgn.contains("Develops"))
    );
    let saved = board.read(|page| page.database_game().cloned());
    assert_eq!(
        saved.map(|game| (game.database, game.game)),
        Some(("tata".into(), 4))
    );
}
