//! The Database page over a scripted core, in a shell holding only it: the databases and their
//! games listed, searched, paged and opened; a database renamed, deleted and tidied of its copies
//! and its players' spellings; a player's report and an event's table read from a game's menu;
//! games deleted, copied, saved and merged into a study; the downloads of a player's games and of
//! a month of strong Lichess games; and the list of databases to manage. The app's end-to-end
//! tests (`apps/gpui/src/e2e/database.rs`) drive the same over a real core.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Pixels};
use kchess_contracts::calls;
use kchess_contracts::types::{
    DatabaseInfo, DatabaseSource, GameDbEventPlayer, GameDbEventReport, GameDbEventResult,
    GameDbImported, GameDbMerged, GameDbName, GameDbNameGroup, GameDbOpening, GameDbPage,
    GameDbPlayerReport, GameDbQuery, GameDbRating, GameDbRecord, GameDbResult, GameDbRow,
    GameDbSide, GameDbSideReport, GameDbSort, GameDbStatus, GameDbStructure, GameResult, GameSite,
    LichessArchive, LichessHeld, PlayerGames, ProfileArea, Speed,
};
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;

use super::{Action, DatabasePage};

/// The database most tests show: a PGN file imported.
const TATA: &str = "tata";

fn database(id: &str, name: &str, source: DatabaseSource, games: u64) -> DatabaseInfo {
    DatabaseInfo {
        id: id.into(),
        name: name.into(),
        source,
        games,
        bytes: games * 1024,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

fn tata() -> DatabaseInfo {
    database(TATA, "Tata Steel", DatabaseSource::Imported, 3)
}

fn game(id: u64, white: &str, black: &str, result: GameResult) -> GameDbRow {
    GameDbRow {
        id,
        white: white.into(),
        black: black.into(),
        white_elo: Some(2800),
        black_elo: Some(2700),
        result,
        event: Some("Tata Steel".into()),
        site: None,
        date: Some("2024.01.20".into()),
        round: None,
        eco: None,
        opening: None,
        plies: 6,
    }
}

/// The games every search finds, newest first.
fn games() -> Vec<GameDbRow> {
    vec![
        game(2, "Gukesh D", "Carlsen, Magnus", GameResult::Draw),
        game(1, "Carlsen, Magnus", "Gukesh D", GameResult::WhiteWins),
        game(3, "Smith", "Jones", GameResult::BlackWins),
    ]
}

const GUKESH_CARLSEN: &str = "Gukesh D against Carlsen, Magnus, 1/2-1/2";
const CARLSEN_GUKESH: &str = "Carlsen, Magnus against Gukesh D, 1-0";
const SMITH_JONES: &str = "Smith against Jones, 0-1";

/// The core's side of the test: the databases it lists, the number of games its searches find
/// and the searches asked of it.
#[derive(Clone, Default)]
struct Core {
    databases: Arc<Mutex<Vec<DatabaseInfo>>>,
    total: Arc<Mutex<u64>>,
    searches: Arc<Mutex<Vec<GameDbQuery>>>,
}

impl Core {
    fn status(&self) -> GameDbStatus {
        GameDbStatus {
            databases: self.databases.lock().expect("the databases").clone(),
            busy: false,
        }
    }

    fn set_total(&self, total: u64) {
        *self.total.lock().expect("the total") = total;
    }
}

/// The page as its tests drive it (`PageWindow`), the analysis board it opens games on, and the
/// core it reads.
struct Database {
    driver: PageWindow<DatabasePage>,
    board: RecordingBoard,
    core: Core,
}

impl std::ops::Deref for Database {
    type Target = PageWindow<DatabasePage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Database {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// The page shown over a scripted core listing `databases`, each of whose searches finds
/// `games()`: three games, unless the test says otherwise (`Core::set_total`).
fn open(cx: &mut gpui_kit::TestAppContext, databases: Vec<DatabaseInfo>) -> Database {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *core.databases.lock().expect("the databases") = databases;
    core.set_total(3);
    let listed = core.clone();
    let searched = core.clone();
    script
        .on::<calls::GameDbStatus>(move |_| Ok(listed.status()))
        .on::<calls::GameDbGames>(move |call| {
            searched
                .searches
                .lock()
                .expect("the searches")
                .push(call.query.clone());
            let total = *searched.total.lock().expect("the total");
            let mut games = games();
            games.truncate(usize::try_from(total).unwrap_or(3));
            Ok(GameDbPage {
                games,
                total,
                offset: call.query.offset,
            })
        })
        .on::<calls::GameDbGame>(|call| Ok(format!("game {}", call.game.0)))
        .answer::<calls::FreeSpace>(None)
        .answer::<calls::SetViewPreference>(());
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        kchess_ui_app::studies::init(&Default::default(), cx);
        script.changed_elsewhere(cx, vec![ProfileArea::GameDb]);
        board
    });
    app.cx().run_until_parked();
    let driver = PageWindow::open(app, script, size(), DatabasePage::new);
    let mut page = Database {
        driver,
        board,
        core,
    };
    page.show();
    page
}

impl Database {
    /// The games listed, by their White, Black and result.
    fn listed(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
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

    /// The search sent last.
    fn searched(&self) -> GameDbQuery {
        self.core
            .searches
            .lock()
            .expect("the searches")
            .last()
            .cloned()
            .expect("a search")
    }

    fn searches(&self) -> usize {
        self.core.searches.lock().expect("the searches").len()
    }

    /// Let a dialog's closing animation end.
    fn after_animations(&mut self) {
        self.wait(Duration::from_secs(1));
    }

    fn dialog_open(&mut self) -> bool {
        self.in_window(|window, cx| window.has_active_dialog(cx))
    }

    /// Let typing settle, so its search is sent.
    fn settle_typing(&mut self) {
        self.wait(kchess_ui_data::player_search::SEARCH_WAIT);
    }

    /// The core lists `databases` now, as after a change elsewhere.
    fn list(&mut self, databases: Vec<DatabaseInfo>) {
        *self.core.databases.lock().expect("the databases") = databases;
        let script = self.script.clone();
        self.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    }

    /// The text typed in the page's field `field`.
    fn typed(
        &mut self,
        field: impl Fn(&DatabasePage) -> gpui_kit::Entity<gpui_kit::component::input::InputState>,
    ) -> String {
        self.read_with(|page, cx| field(page).read(cx).value().to_string())
    }
}

/// Choose the item `down` places under the one chosen in the select named `label`, by keys.
fn choose(page: &mut Database, label: &str, down: usize) {
    page.click_label(label);
    for _ in 0..down {
        page.press("down");
    }
    page.press("enter");
}

/// Delete database asks first, then deletes the database shown; the page shows the one left.
#[gpui_kit::test]
fn a_database_is_deleted_after_asking(cx: &mut gpui_kit::TestAppContext) {
    let master = database("master", "Broadcast games", DatabaseSource::Master, 10);
    let mut page = open(cx, vec![tata(), master.clone()]);
    let core = page.core.clone();
    page.script.on::<calls::GameDbDelete>(move |call| {
        core.databases
            .lock()
            .expect("the databases")
            .retain(|info| info.id != call.database.0);
        Ok(core.status())
    });
    page.click("database-delete");
    assert_eq!(page.script.count::<calls::GameDbDelete>(), 0, "asked first");
    page.click("ok");
    let deleted = page.script.calls::<calls::GameDbDelete>();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0][0].as_str(), Some(TATA));
    assert_eq!(page.searched().database, "master");
}

fn names(names: &[(&str, u64)]) -> GameDbNameGroup {
    GameDbNameGroup {
        names: names
            .iter()
            .map(|(name, games)| GameDbName {
                name: (*name).into(),
                games: *games,
            })
            .collect(),
    }
}

fn record(games: u64, wins: u64, draws: u64, losses: u64) -> GameDbRecord {
    GameDbRecord {
        games,
        wins,
        draws,
        losses,
    }
}

fn carlsen() -> GameDbPlayerReport {
    let mut best = game(1, "Carlsen, Magnus", "Gukesh D", GameResult::WhiteWins);
    best.black_elo = Some(2725);
    GameDbPlayerReport {
        name: "Carlsen, Magnus".into(),
        first_year: Some(2023),
        last_year: Some(2024),
        white: GameDbSideReport {
            record: record(2, 2, 0, 0),
            openings: vec![GameDbOpening {
                name: "Ruy Lopez".into(),
                record: record(2, 2, 0, 0),
            }],
        },
        black: GameDbSideReport {
            record: record(1, 0, 1, 0),
            openings: Vec::new(),
        },
        ratings: vec![
            GameDbRating {
                year: 2023,
                month: 5,
                rating: 2850,
            },
            GameDbRating {
                year: 2024,
                month: 1,
                rating: 2830,
            },
        ],
        best: vec![best],
    }
}

fn player(name: &str, half_points: u32, results: Vec<GameDbEventResult>) -> GameDbEventPlayer {
    GameDbEventPlayer {
        name: name.into(),
        rating: Some(2700),
        half_points,
        wins: half_points / 2,
        draws: half_points % 2,
        losses: 0,
        tiebreak_quarters: 3,
        performance: Some(2800),
        results,
    }
}

fn result(game: u64, opponent: u32, white: bool, half_points: u8) -> GameDbEventResult {
    GameDbEventResult {
        game,
        opponent,
        white,
        half_points,
        round: Some("1".into()),
    }
}

/// A game's menu deletes it after asking; the search's menu deletes every game it finds.
#[gpui_kit::test]
fn games_are_deleted_one_or_all_found_after_asking(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script.answer::<calls::GameDbDeleteGames>(1);
    page.click(("database-game-actions", 2usize));
    page.click_label("Delete game");
    assert!(page.dialog_open());
    page.click("ok");
    let deleted = page.script.calls::<calls::GameDbDeleteGames>();
    assert_eq!(deleted[0][0].as_str(), Some(TATA));
    assert_eq!(deleted[0][1], serde_json::json!([3]));
    page.after_animations();
    page.script
        .answer::<calls::GameDbRestoreDeleted>(GameDbImported {
            database: tata(),
            added: 1,
            skipped: 0,
        });
    page.click("undo-delete-games");
    let restored = page.script.calls::<calls::GameDbRestoreDeleted>();
    assert_eq!(restored[0][0].as_str(), Some(TATA));
    page.after_animations();

    page.click_label("Draws");
    page.click("database-found");
    page.click_label("Delete these games…");
    assert!(page.dialog_open());
    page.click("ok");
    let deleted = page.script.calls::<calls::GameDbDeleteGames>();
    assert_eq!(deleted.len(), 2);
    assert!(deleted[1][1].is_null(), "no games listed: the search");
    assert_eq!(deleted[1][2]["result"], serde_json::json!("draw"));
    assert_eq!(deleted[1][2]["offset"], serde_json::json!(0));
}

/// A game's menu copies it to another database, picked in a dialog.
#[gpui_kit::test]
fn a_game_is_copied_to_another_database(cx: &mut gpui_kit::TestAppContext) {
    let master = database("master", "Broadcast games", DatabaseSource::Master, 10);
    let mut page = open(cx, vec![tata(), master.clone()]);
    page.script
        .answer::<calls::GameDbCopyGames>(GameDbImported {
            database: master,
            added: 1,
            skipped: 0,
        });
    page.click(("database-game-actions", 0usize));
    page.click_label("Copy to database…");
    page.click("target-confirm");
    let copied = page.script.calls::<calls::GameDbCopyGames>();
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0][0].as_str(), Some(TATA));
    assert_eq!(copied[0][1], serde_json::json!([2]));
}

/// The chapter the games were merged into, opened on the analysis board.
fn merged_chapter() -> Opened {
    Opened::StudyLine {
        study: "s1".into(),
        chapter: "c1".into(),
        moves: Vec::new(),
    }
}

/// A game's menu → Save as PGN asks where, then writes it there.
#[gpui_kit::test]
fn a_game_is_saved_as_a_pgn_file(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script.answer::<calls::GameDbExport>(1);
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("carlsen");
    page.click(("database-game-actions", 1usize));
    page.click_label("Save as PGN…");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    page.settle();
    let saved = page.script.calls::<calls::GameDbExport>();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0][0].as_str(), Some(TATA));
    let path = saved[0][1].as_str().expect("a path");
    assert!(path.ends_with("carlsen.pgn"), "{path}");
    assert_eq!(saved[0][2], serde_json::json!([1]));
}

/// Add games → Player's games downloads the name typed, on the site, period and speeds chosen;
/// once in, the page shows the player's database filtered by their name.
#[gpui_kit::test]
fn a_player_s_games_are_downloaded_and_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    let mut theirs = database("player-hikaru", "hikaru", DatabaseSource::Player, 50);
    theirs.player = Some(PlayerGames {
        site: GameSite::Chesscom,
        username: "hikaru".into(),
        months: Some(12),
        speeds: Some(vec![Speed::Blitz]),
        rated: false,
    });
    let core = page.core.clone();
    let installed = theirs.clone();
    page.script.on::<calls::GameDbPlayerInstall>(move |_| {
        core.databases
            .lock()
            .expect("the databases")
            .push(installed.clone());
        Ok(GameDbImported {
            database: installed.clone(),
            added: 50,
            skipped: 0,
        })
    });
    page.click("database-add");
    page.click_label("Player's games…");
    assert_eq!(page.disabled("player-download"), Some(true), "no name yet");
    page.click_label("Username");
    page.type_text("hikaru");
    page.click("player-speed-blitz");
    page.click("player-speed-ultraBullet");
    page.click_label("Chess.com");
    page.click("player-rated");
    page.click("player-download");
    let asked = page.script.calls::<calls::GameDbPlayerInstall>();
    assert_eq!(asked.len(), 1);
    let request: PlayerGames =
        serde_json::from_value(asked[0][0].clone()).expect("a player's download");
    assert_eq!(request, theirs.player.clone().expect("the request"));
    assert_eq!(
        page.read(|page| page.database.clone()).as_deref(),
        Some("player-hikaru")
    );
    assert_eq!(page.typed(|page| page.player_input.clone()), "hikaru");
    assert_eq!(page.searched().player.as_deref(), Some("hikaru"));

    // Update games asks again with what was asked before.
    page.after_animations();
    page.click("database-update-player");
    page.click("player-download");
    let asked = page.script.calls::<calls::GameDbPlayerInstall>();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1], asked[0]);
}

fn archive() -> LichessArchive {
    LichessArchive {
        months: vec!["2026-11".into(), "2026-10".into(), "2026-09".into()],
        held: vec![
            LichessHeld {
                min_rating: 2400,
                months: vec!["2026-11".into()],
            },
            LichessHeld {
                min_rating: 2200,
                months: vec!["2026-11".into(), "2026-10".into(), "2026-09".into()],
            },
        ],
    }
}

