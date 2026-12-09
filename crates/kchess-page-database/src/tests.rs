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
    many: Arc<Mutex<Option<u64>>>,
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
            if let Some(many) = *searched.many.lock().expect("the rows") {
                games = (0..many)
                    .map(|n| game(100 + n, &format!("White {n}"), "Black", GameResult::Draw))
                    .collect();
            }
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

/// A page with no database says where a PGN file goes, and offers nothing to delete.
#[gpui_kit::test]
fn with_no_database_the_page_asks_for_a_file(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new());
    assert!(page.shows("database-empty"));
    assert!(!page.shows("database-delete"));
    assert!(page.shows("database-manage"), "Manage is always there");
    assert_eq!(page.searches(), 0, "nothing to search");
}

/// The first database is shown with its games, newest first, a page of 20 at a time; its own
/// row names it and offers what may be done with it.
#[gpui_kit::test]
fn the_first_database_s_games_are_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![
            tata(),
            database("master", "Broadcast games", DatabaseSource::Master, 10),
        ],
    );
    assert_eq!(page.listed(), [GUKESH_CARLSEN, CARLSEN_GUKESH, SMITH_JONES]);
    let asked = page.searched();
    assert_eq!(asked.database, TATA);
    assert_eq!((asked.offset, asked.limit), (0, 20));
    assert_eq!(asked.sort, Some(GameDbSort::Newest));
    assert_eq!(asked.player, None);
    assert_eq!(page.label("database-found").as_deref(), Some("All 3 games"));
    assert!(page.shows("database-rename"));
    assert!(page.shows("database-tidy"));
    assert!(page.shows("database-delete"));
    assert!(!page.shows("database-clear"), "nothing to clear");
}

/// A search that finds nothing says so, and one the core fails shows why with no games.
#[gpui_kit::test]
fn a_search_that_finds_nothing_or_fails_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.core.set_total(0);
    page.click_label("Draws");
    assert!(page.listed().is_empty());
    assert!(!page.shows("database-found"), "no games to act on");
    assert!(page.read(|page| page.loading.error().is_none()));

    page.script
        .fail::<calls::GameDbGames>("the database is locked");
    page.click_label("White won");
    assert!(page.listed().is_empty());
    assert!(!page.shows("database-found"));
    assert!(page.read(|page| page.loading.error().is_some()));
    assert_eq!(
        page.read(|page| page.asked.clone()),
        None,
        "sent again on the next change"
    );
}

/// The player typed, a result and Clear filters each send their search: typing once it settles,
/// a result at once; clearing every filter brings back the first search.
#[gpui_kit::test]
fn the_filters_search_and_clear_filters_clears_them(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    let first = page.searches();
    page.click_label("Player");
    page.type_text("Carlsen");
    assert_eq!(page.searches(), first, "not while typing");
    page.settle_typing();
    let asked = page.searched();
    assert_eq!(asked.player.as_deref(), Some("Carlsen"));
    assert_eq!(asked.side, Some(GameDbSide::Either));
    assert!(
        page.shows_label("Player's side"),
        "a player's side to choose"
    );

    page.click_label("Draws");
    assert_eq!(page.searched().result, Some(GameDbResult::Draw));
    page.click_label("Black won");
    assert_eq!(page.searched().result, Some(GameDbResult::Black));

    page.click_label("Event");
    page.type_text("Tata");
    page.click_label("From year");
    page.type_text("2023");
    page.click_label("To year");
    page.type_text("20");
    page.settle_typing();
    let asked = page.searched();
    assert_eq!(asked.event.as_deref(), Some("Tata"));
    assert_eq!(asked.year_from, Some(2023));
    assert_eq!(asked.year_to, None, "a year half typed filters nothing");

    let actions = page.read_with(|page, cx| page.actions(cx));
    assert!(actions.contains(&Action::ClearFilters));
    page.click("database-clear");
    let asked = page.searched();
    assert_eq!(
        (asked.player, asked.event, asked.result, asked.year_from),
        (None, None, None, None)
    );
    assert_eq!(page.typed(|page| page.player_input.clone()), "");
    assert!(!page.shows("database-clear"));
}

/// More filters opens the filters that replay each game; what they read as is searched, what
/// does not yet (a number too large, material half typed) filters nothing.
#[gpui_kit::test]
fn more_filters_search_by_length_material_and_pieces(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    assert!(!page.shows_label("Min moves"));
    page.click("database-more");
    assert!(page.shows_label("Min moves"));
    page.click_label("Min moves");
    page.type_text("20");
    page.click_label("Max moves");
    page.type_text("9999");
    page.click_label("Material");
    page.type_text("R vs B");
    page.click_label("Pieces");
    page.type_text("Nd");
    page.settle_typing();
    let asked = page.searched();
    assert_eq!(asked.min_moves, Some(20));
    assert_eq!(asked.max_moves, None, "past the most moves a field takes");
    assert_eq!(asked.material.as_deref(), Some("R vs B"));
    assert_eq!(asked.pieces, None, "pieces half typed");
    page.type_text("5 vs e6");
    page.settle_typing();
    assert_eq!(page.searched().pieces.as_deref(), Some("Nd5 vs e6"));

    // Closed, More filters stays open while one of its filters is set.
    page.click("database-more");
    assert!(page.shows_label("Min moves"));
    let page_entity = page.page.clone();
    page.in_window(move |window, cx| {
        DatabasePage::act(&page_entity, Action::ClearFilters, window, cx)
    });
    let asked = page.searched();
    assert_eq!(
        (asked.min_moves, asked.material, asked.pieces),
        (None, None, None)
    );
    assert!(!page.shows_label("Min moves"));
}

/// The pager reads the next page; a page past the end once games went (deleted elsewhere) reads
/// the last page there is instead.
#[gpui_kit::test]
fn the_pager_reads_the_next_page_and_never_past_the_last(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.core.set_total(45);
    page.click_label("Draws");
    assert_eq!(page.searched().offset, 0);
    page.click_label("Next page");
    assert_eq!(page.searched().offset, 20);
    page.click_label("Next page");
    assert_eq!(page.searched().offset, 40);

    // Games went: the third page is past the end, and the last one left is read.
    page.core.set_total(3);
    let before = page.searches();
    page.on_page(|page, _, cx| page.load(cx));
    assert_eq!(page.searches(), before + 2, "the page asked, then the last");
    assert_eq!(page.searched().offset, 0);
    assert_eq!(page.read(|page| page.page), 0);
}

#[gpui_kit::test]
fn a_page_of_200_games_draws_only_the_rows_in_view(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![database(TATA, "Tata Steel", DatabaseSource::Imported, 200)],
    );
    page.core.set_total(200);
    *page.core.many.lock().expect("the rows") = Some(200);
    page.on_page(|page, _, cx| page.reload(cx));
    page.settle();
    assert_eq!(page.read(|page| page.games.len()), 200);
    let drawn = |page: &mut Database| {
        (0..200usize)
            .filter(|row| page.shows(("database-game", *row)))
            .count()
    };
    let first = drawn(&mut page);
    assert!(first > 0, "the rows in view are drawn");
    assert!(first < 100, "{first} of 200 rows were drawn");
    assert!(!page.shows(("database-game", 199usize)));
    page.on_page(|page, _, _| {
        page.rows.scroll_to(gpui_kit::ListOffset {
            item_ix: 195,
            offset_in_item: gpui_kit::px(0.),
        })
    });
    page.settle();
    assert!(page.shows(("database-game", 199usize)));
    assert!(!page.shows(("database-game", 0usize)));
}

/// A game clicked opens on the analysis board.
#[gpui_kit::test]
fn a_game_clicked_opens_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.click(("database-game", 1usize));
    assert_eq!(*page.board.opened(), [Opened::pgn("game 1")]);
    let read = page.script.calls::<calls::GameDbGame>();
    assert_eq!(read[0][0].as_str(), Some(TATA));
    assert_eq!(read[0][1].as_u64(), Some(1));
}

/// Another database chosen in the picker shows its games, and is the one kept for next time; a
/// database deleted elsewhere is replaced by the first left.
#[gpui_kit::test]
fn the_database_chosen_is_shown_and_one_gone_is_replaced(cx: &mut gpui_kit::TestAppContext) {
    let master = database("master", "Broadcast games", DatabaseSource::Master, 10);
    let mut page = open(cx, vec![tata(), master.clone()]);
    choose(&mut page, "Database", 1);
    assert_eq!(page.searched().database, "master");
    let kept = page.read_with(|_, cx| super::stored(cx).database);
    assert_eq!(kept.as_deref(), Some("master"));

    page.list(vec![tata()]);
    assert_eq!(
        page.read(|page| page.database.clone()).as_deref(),
        Some(TATA)
    );
    assert_eq!(page.searched().database, TATA);

    // Games added to the database shown read its page again.
    let before = page.searches();
    let mut grown = tata();
    grown.games = 4;
    page.list(vec![grown]);
    assert_eq!(page.searches(), before + 1);
}

/// Rename asks for the new name; a name the core refuses keeps the dialog open with why, and one
/// it takes closes it.
#[gpui_kit::test]
fn a_database_is_renamed_unless_the_name_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script
        .fail::<calls::GameDbRename>("Another database is named Tata 2024.");
    page.click("database-rename");
    page.press("secondary-a");
    page.type_text("Tata 2024");
    page.click("name-confirm");
    assert_eq!(
        page.label("name-error").as_deref(),
        Some("Another database is named Tata 2024.")
    );
    assert!(page.shows("name-confirm"), "the dialog stays");

    let core = page.core.clone();
    page.script.on::<calls::GameDbRename>(move |call| {
        let mut databases = core.databases.lock().expect("the databases");
        for info in databases.iter_mut() {
            if info.id == call.database.0 {
                info.name = call.name.0.clone();
            }
        }
        drop(databases);
        Ok(core.status())
    });
    page.click("name-confirm");
    page.after_animations();
    assert!(!page.shows("name-confirm"), "the dialog closed");
    let renamed = page.script.calls::<calls::GameDbRename>();
    assert_eq!(
        renamed.last().map(|call| call[1].clone()),
        Some("Tata 2024".into())
    );
    assert_eq!(
        page.read(|page| page.listed.clone()),
        [(TATA.to_string(), "Tata 2024".to_string())]
    );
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

/// Your games are kept by KChess: neither renamed nor tidied, and their games neither deleted
/// one by one nor by search, but still copied and saved.
#[gpui_kit::test]
fn your_games_are_neither_renamed_tidied_nor_deleted_from(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![database("own", "Your games", DatabaseSource::Own, 3)],
    );
    assert!(!page.shows("database-rename"));
    assert!(!page.shows("database-tidy"));
    page.click(("database-game-actions", 0usize));
    assert!(page.shows_label("Copy to database…"));
    assert!(page.shows_label("Save as PGN…"));
    assert!(!page.shows_label("Delete game"));
}

/// Remove duplicate games counts them first: none says so with nothing to confirm; some ask,
/// then are removed, and the page says how many went.
#[gpui_kit::test]
fn duplicates_are_counted_then_removed_after_asking(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script.answer::<calls::GameDbDuplicates>(0);
    page.click("database-tidy");
    page.click_label("Remove duplicate games…");
    assert!(!page.dialog_open(), "nothing to remove");

    page.script
        .answer::<calls::GameDbDuplicates>(2)
        .answer::<calls::GameDbRemoveDuplicates>(2);
    page.click("database-tidy");
    page.click_label("Remove duplicate games…");
    assert!(page.dialog_open());
    assert_eq!(
        page.script.count::<calls::GameDbRemoveDuplicates>(),
        0,
        "asked first"
    );
    page.click("ok");
    let removed = page.script.calls::<calls::GameDbRemoveDuplicates>();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0][0].as_str(), Some(TATA));

    page.script
        .fail::<calls::GameDbDuplicates>("the database is locked");
    // The notification of the copies removed goes, uncovering the button under it.
    page.wait(Duration::from_secs(10));
    page.click("database-tidy");
    page.click_label("Remove duplicate games…");
    assert!(!page.shows("ok"), "nothing asked when the count failed");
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

/// Merge player names lists each player's spellings; Merge gives one group's games the name
/// chosen, and the group leaves the list; Merge all merges the rest; a merge refused says why.
#[gpui_kit::test]
fn player_names_are_merged_into_the_one_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script
        .answer::<calls::GameDbNameGroups>(vec![
            names(&[("Carlsen, Magnus", 10), ("Carlsen, M", 2)]),
            names(&[("Ding, Liren", 5), ("Ding L", 1)]),
            names(&[("Gukesh D", 4), ("Gukesh, D", 1)]),
        ])
        .answer::<calls::GameDbMergeNames>(1);
    page.click("database-tidy");
    page.click_label("Merge player names…");
    assert_eq!(
        page.label(("names-merge", 0usize)).as_deref(),
        Some("Merge into Carlsen, Magnus")
    );
    page.click_label("Carlsen, M");
    page.click_label("Merge into Carlsen, M");
    let merged = page.script.calls::<calls::GameDbMergeNames>();
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0][0].as_str(), Some(TATA));
    assert_eq!(merged[0][1].as_str(), Some("Carlsen, M"));
    assert_eq!(merged[0][2], serde_json::json!(["Carlsen, Magnus"]));
    assert!(!page.shows_label("Merge into Carlsen, M"), "the group left");
    assert!(page.shows_label("Merge into Ding, Liren"));

    let reads = page.script.count::<calls::GameDbStatus>();
    page.click("names-merge-all");
    let merged = page.script.calls::<calls::GameDbMergeNames>();
    assert_eq!(merged.len(), 3);
    assert_eq!(merged[1][1].as_str(), Some("Ding, Liren"));
    assert_eq!(merged[2][1].as_str(), Some("Gukesh D"));
    assert!(
        !page.shows(("names-merge", 0usize)),
        "no names left to merge"
    );
    assert!(
        page.script.count::<calls::GameDbStatus>() > reads,
        "the databases read again under their names"
    );
    page.click("names-done");
    page.after_animations();

    page.script
        .answer::<calls::GameDbNameGroups>(vec![names(&[("Smith", 3), ("Smith, J", 1)])])
        .fail::<calls::GameDbMergeNames>("the database is locked");
    page.click("database-tidy");
    page.click_label("Merge player names…");
    assert_eq!(
        page.disabled("names-merge-all"),
        Some(true),
        "one group alone"
    );
    page.click_label("Merge into Smith");
    assert!(page.shows("names-error"));
    assert!(page.shows_label("Merge into Smith"), "the group stays");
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

/// A game's menu opens a report on either player: their games, years and ratings, how they did
/// with each colour, and their best wins, one of which opens on the board; Show games lists
/// their games on the page.
#[gpui_kit::test]
fn a_player_s_report_reads_their_games_and_opens_them(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script.answer::<calls::GameDbPlayer>(carlsen());
    page.click(("database-game-actions", 1usize));
    page.click_label("About Carlsen, Magnus");
    let asked = page.script.calls::<calls::GameDbPlayer>();
    assert_eq!(asked[0][1].as_str(), Some("Carlsen, Magnus"));
    assert_eq!(
        page.label("report-summary").as_deref(),
        Some("3 games · 2023–2024 · Rated 2830 · Peak 2850")
    );
    assert_eq!(
        page.label("report-white").as_deref(),
        Some("As White: 2 games")
    );
    assert_eq!(
        page.label("report-black").as_deref(),
        Some("As Black: 1 game")
    );
    assert_eq!(
        page.label(("report-white", 0usize)).as_deref(),
        Some("Ruy Lopez, 2 games, Won 2 · Drawn 0 · Lost 0 · 100%")
    );
    page.click_label("Won against Gukesh D");
    assert_eq!(*page.board.opened(), [Opened::pgn("game 1")]);
    page.after_animations();
    assert!(!page.shows("report-summary"), "the report closed");

    page.click(("database-game-actions", 1usize));
    page.click_label("About Gukesh D");
    page.click("report-games");
    page.after_animations();
    assert_eq!(page.typed(|page| page.player_input.clone()), "Gukesh D");
    assert_eq!(page.searched().player.as_deref(), Some("Gukesh D"));
}

/// A report the core cannot read says why.
#[gpui_kit::test]
fn a_report_that_cannot_be_read_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script
        .fail::<calls::GameDbPlayer>("the database is locked");
    page.click(("database-game-actions", 0usize));
    page.click_label("About Gukesh D");
    assert!(!page.shows("report-summary"));
    assert!(page.dialog_open());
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

/// A game's menu opens its event's table: its standings, and the crosstable, whose result opens
/// its game and whose player opens their report.
#[gpui_kit::test]
fn an_event_s_table_reads_its_standings_and_opens_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script
        .answer::<calls::GameDbEvent>(GameDbEventReport {
            name: "Tata Steel".into(),
            site: Some("Wijk aan Zee".into()),
            first_date: Some("2024.01.20".into()),
            last_date: Some("2024.01.21".into()),
            games: 2,
            players: vec![
                player(
                    "Carlsen, Magnus",
                    3,
                    vec![result(1, 1, true, 2), result(2, 1, false, 1)],
                ),
                player(
                    "Gukesh D",
                    1,
                    vec![result(1, 0, false, 0), result(2, 0, true, 1)],
                ),
            ],
        })
        .answer::<calls::GameDbPlayer>(carlsen());
    page.click(("database-game-actions", 1usize));
    page.click_label("Event table");
    let asked = page.script.calls::<calls::GameDbEvent>();
    assert_eq!(asked[0][1].as_u64(), Some(1));
    assert_eq!(
        page.label("event-summary").as_deref(),
        Some("Wijk aan Zee · 2024.01.20–2024.01.21 · 2 games · 2 players")
    );
    assert_eq!(
        page.label(("event-player", 0usize)).as_deref(),
        Some("1. Carlsen, Magnus, 1½ points, won 1, drew 1, lost 0")
    );
    page.click_label("Carlsen, Magnus against Gukesh D, round 1: 1");
    assert_eq!(*page.board.opened(), [Opened::pgn("game 1")]);
    page.after_animations();

    page.click(("database-game-actions", 1usize));
    page.click_label("Event table");
    page.click(("event-player", 0usize));
    page.after_animations();
    assert_eq!(
        page.label("report-summary").as_deref(),
        Some("3 games · 2023–2024 · Rated 2830 · Peak 2850")
    );
}

/// An event of more players than the crosstable holds shows their standings alone; one the core
/// cannot read says why.
#[gpui_kit::test]
fn a_large_event_shows_its_standings_alone(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    let players = (0..20)
        .map(|place| player(&format!("Player {place}"), 2, Vec::new()))
        .collect();
    page.script.answer::<calls::GameDbEvent>(GameDbEventReport {
        name: "Open".into(),
        site: None,
        first_date: Some("2024.01.20".into()),
        last_date: Some("2024.01.20".into()),
        games: 100,
        players,
    });
    page.click(("database-game-actions", 0usize));
    page.click_label("Event table");
    assert_eq!(
        page.label("event-summary").as_deref(),
        Some("2024.01.20 · 100 games · 20 players")
    );
    assert!(page.shows(("event-player", 19usize)));
    page.in_window(|window, cx| window.close_all_dialogs(cx));
    page.after_animations();

    page.script
        .fail::<calls::GameDbEvent>("the database is locked");
    page.click(("database-game-actions", 0usize));
    page.click_label("Event table");
    assert!(!page.shows("event-summary"));
    assert!(page.dialog_open());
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

/// The search's menu merges the games found into a new study, whose chapter then opens on the
/// board.
#[gpui_kit::test]
fn the_games_found_are_merged_into_a_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script.answer::<calls::GameDbMergeGames>(GameDbMerged {
        study: "s1".into(),
        chapter: "c1".into(),
        merged: 3,
        left_out: 0,
        no_room: 0,
        saved: Default::default(),
    });
    page.click("database-found");
    page.click_label("Merge into a study…");
    page.click("target-confirm");
    let merged = page.script.calls::<calls::GameDbMergeGames>();
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0][0].as_str(), Some(TATA));
    assert_eq!(*page.board.opened(), [merged_chapter()]);

    page.script
        .fail::<calls::GameDbMergeGames>("the study is full");
    page.after_animations();
    page.click("database-found");
    page.click_label("Merge into a study…");
    page.click("target-confirm");
    assert_eq!(
        *page.board.opened(),
        [merged_chapter()],
        "nothing more opened"
    );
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

/// A game's menu → Guess the move opens it on Practice as the side that won.
#[gpui_kit::test]
fn a_game_is_guessed_from_its_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.click(("database-game-actions", 2usize));
    page.click_label("Guess the move");
    let guessed: Vec<String> = page
        .opened()
        .into_iter()
        .filter(|opened| opened.starts_with("Practice:"))
        .collect();
    assert_eq!(
        guessed,
        [r#"Practice:GuessMoves { pgn: "game 3", side: Some(Black) }"#]
    );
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

/// A name the site would refuse is said in the dialog, which stays open.
#[gpui_kit::test]
fn a_player_s_name_the_site_refuses_is_said(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    let page_entity = page.page.clone();
    page.in_window(move |window, cx| DatabasePage::act(&page_entity, Action::Player, window, cx));
    page.click_label("Username");
    page.type_text("no spaces");
    page.click("player-download");
    assert_eq!(
        page.label("player-error").as_deref(),
        Some("Enter a valid Lichess username.")
    );
    assert_eq!(page.script.count::<calls::GameDbPlayerInstall>(), 0);
    page.click("player-cancel");
    page.after_animations();
    assert!(!page.shows("player-download"));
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

/// Add games → Lichess games offers the newest month the floor's database lacks with its size,
/// and downloads it; once in, the page shows that database.
#[gpui_kit::test]
fn a_month_of_lichess_games_is_downloaded_and_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    let strong = database("lichess-2400", "Lichess 2400+", DatabaseSource::Lichess, 9);
    let core = page.core.clone();
    let installed = strong.clone();
    page.script
        .answer::<calls::GameDbLichessMonths>(archive())
        .on::<calls::GameDbLichessSize>(|call| {
            Ok(Some(if call.month.0 == "2026-10" {
                1024 * 1024
            } else {
                2048
            }))
        })
        .on::<calls::GameDbLichessInstall>(move |_| {
            core.databases
                .lock()
                .expect("the databases")
                .push(installed.clone());
            Ok(GameDbImported {
                database: installed.clone(),
                added: 9,
                skipped: 0,
            })
        });
    page.click("database-add");
    page.click_label("Lichess games…");
    assert_eq!(
        page.label("lichess-download").as_deref(),
        Some("Download · 1.0 MB")
    );
    let sized = page.script.calls::<calls::GameDbLichessSize>();
    assert_eq!(
        sized[0][0].as_str(),
        Some("2026-10"),
        "the newest month lacking"
    );
    choose(&mut page, "Month", 1);
    assert_eq!(
        page.label("lichess-download").as_deref(),
        Some("Download · 2.0 KB")
    );
    page.click("lichess-download");
    let asked = page.script.calls::<calls::GameDbLichessInstall>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0]["month"].as_str(), Some("2026-09"));
    assert_eq!(asked[0][0]["minRating"].as_u64(), Some(2400));
    assert_eq!(
        page.read(|page| page.database.clone()).as_deref(),
        Some("lichess-2400")
    );
}

/// Add a month, on a Lichess database whose every month is in, says so and has nothing to
/// download; months that cannot be read say why.
#[gpui_kit::test]
fn a_lichess_database_with_every_month_has_nothing_to_add(cx: &mut gpui_kit::TestAppContext) {
    let mut strong = database("lichess-2200", "Lichess 2200+", DatabaseSource::Lichess, 9);
    strong.lichess_rating = Some(2200);
    let mut page = open(cx, vec![strong]);
    page.script.answer::<calls::GameDbLichessMonths>(archive());
    page.click("database-update-lichess");
    assert!(!page.shows_label("Month"), "no month to choose");
    assert_eq!(page.disabled("lichess-download"), Some(true));
    assert_eq!(page.script.count::<calls::GameDbLichessSize>(), 0);
    page.click("lichess-cancel");
    page.after_animations();

    page.script
        .fail::<calls::GameDbLichessMonths>("Lichess cannot be reached");
    page.click("database-update-lichess");
    assert!(page.shows("lichess-error"));
    assert_eq!(page.disabled("lichess-download"), Some(true));
}

/// A download that would leave the disk almost full asks first, and goes ahead once told to.
#[gpui_kit::test]
fn a_download_asks_first_when_the_disk_is_almost_full(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.script
        .answer::<calls::FreeSpace>(Some(1024 * 1024))
        .fail::<calls::GameDbTcecInstall>("the download stopped");
    page.click("database-add");
    page.click_label(super::TCEC_LABEL);
    assert!(page.dialog_open());
    page.click("cancel");
    page.after_animations();
    assert!(!page.dialog_open());
    assert_eq!(
        page.script.count::<calls::GameDbTcecInstall>(),
        0,
        "Cancel downloads nothing"
    );

    page.click("database-add");
    page.click_label(super::TCEC_LABEL);
    assert!(page.dialog_open());
    assert_eq!(page.script.count::<calls::GameDbTcecInstall>(), 0);
    page.click("ok");
    assert_eq!(page.script.count::<calls::GameDbTcecInstall>(), 1);
}

/// Manage lists every database with what it holds and their total, each with its Update,
/// Rename and Delete; Delete asks first, and Update closes the list to download.
#[gpui_kit::test]
fn the_databases_are_listed_to_manage(cx: &mut gpui_kit::TestAppContext) {
    let master = database("master", "Broadcast games", DatabaseSource::Master, 10);
    let own = database("own", "Your games", DatabaseSource::Own, 2);
    let mut page = open(cx, vec![tata(), master, own]);
    page.script
        .fail::<calls::GameDbMasterInstall>("the download stopped")
        .fail::<calls::GameDbDelete>("the database is in use");
    page.click("database-manage");
    let row = page.label(("manage-database", 0usize)).expect("a row");
    assert!(
        row.starts_with("Tata Steel, Imported · 3 games · "),
        "{row}"
    );
    let total = page.label("manage-total").expect("the total");
    assert!(total.starts_with("Total "), "{total}");
    assert!(
        !page.shows(("manage-update", 0usize)),
        "a file has nothing to fetch"
    );
    assert!(page.shows(("manage-update", 1usize)));
    assert!(
        !page.shows(("manage-rename", 2usize)),
        "Your games keep their name"
    );

    page.click(("manage-rename", 0usize));
    assert!(page.shows("name-confirm"));
    page.click("name-cancel");
    page.after_animations();
    assert!(!page.shows("name-confirm"));

    // The list stays open under the dialogs it opens.
    page.click(("manage-delete", 1usize));
    page.click("ok");
    assert_eq!(page.script.count::<calls::GameDbDelete>(), 1);
    page.after_animations();

    page.click(("manage-update", 1usize));
    assert_eq!(page.script.count::<calls::GameDbMasterInstall>(), 1);
    page.after_animations();
    assert!(!page.dialog_open(), "the list closed");
}

/// While an import runs, the page offers no other download nor any change to a database.
#[gpui_kit::test]
fn nothing_is_changed_while_an_import_runs(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![tata()],
            busy: true,
        })
        .answer::<calls::GameDbGames>(GameDbPage {
            games: games(),
            total: 3,
            offset: 0,
        });
    app.with_window(|_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    app.cx().run_until_parked();
    let mut page = PageWindow::open(app, script, size(), DatabasePage::new);
    page.show();
    assert!(!page.shows("database-add"));
    assert!(!page.shows("database-delete"));
    assert!(!page.shows("database-tidy"));
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert_eq!(actions, [Action::Manage]);
    page.click(("database-game-actions", 0usize));
    assert!(!page.shows_label("Copy to database…"));
    assert!(page.shows_label("Save as PGN…"));
}

/// The games at a position are searched from a link, and Any position searches every game again.
#[gpui_kit::test]
fn games_at_a_position_are_searched_until_cleared(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    page.in_window(|window, cx| kchess_ui_nav::link::follow(Link::GamesAt(fen.into()), window, cx));
    assert_eq!(page.searched().position.as_deref(), Some(fen));
    page.click_label("Any position");
    assert_eq!(page.searched().position, None);
}

/// Insights' structure opens a player's games of a database with More filters open on it.
#[gpui_kit::test]
fn games_with_a_structure_are_searched_with_more_filters_open(cx: &mut gpui_kit::TestAppContext) {
    let master = database("master", "Broadcast games", DatabaseSource::Master, 10);
    let mut page = open(cx, vec![tata(), master]);
    let link = Link::GamesWithStructure {
        database: "master".into(),
        player: "Carlsen".into(),
        structure: GameDbStructure::Carlsbad,
    };
    page.in_window(move |window, cx| kchess_ui_nav::link::follow(link, window, cx));
    let asked = page.searched();
    assert_eq!(asked.database, "master");
    assert_eq!(asked.player.as_deref(), Some("Carlsen"));
    assert_eq!(asked.structure, Some(GameDbStructure::Carlsbad));
    assert!(page.shows_label("Pawn structure"));
}

/// The order and page size chosen are searched and kept for the next time the page opens.
#[gpui_kit::test]
fn the_order_and_page_size_are_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    choose(&mut page, "Order", 2);
    assert_eq!(page.searched().sort, Some(GameDbSort::Rating));
    choose(&mut page, "Games per page", 1);
    assert_eq!(page.searched().limit, 50);
    let kept = page.read_with(|_, cx| super::stored(cx));
    assert_eq!(kept.sort.as_deref(), Some("rating"));
    assert_eq!(kept.page_size, Some(50));

    page.driver.reopen(Some(size()), DatabasePage::new);
    page.show();
    let asked = page.searched();
    assert_eq!((asked.sort, asked.limit), (Some(GameDbSort::Rating), 50));
}

/// Another page's "Games with this position" (the analysis board's) follows a link that
/// opens this page on the games that reached the position, without naming this crate.
#[gpui_kit::test]
fn games_at_a_position_open_here_through_a_link(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = Started::scripted(cx);
    let (page, shell) = app.with_window(|window, cx| {
        let page = cx.new(|cx| DatabasePage::new(window, cx));
        let shell = Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        (page, shell)
    });
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    app.with_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::GamesAt(fen.into()), window, cx)
    });
    let shown = app.with_window(|_, cx| page.read(cx).position.clone());
    assert_eq!(shown.as_deref(), Some(fen));
    assert_eq!(
        *shell.opened.borrow(),
        [format!("Database:GamesAt({fen:?})")]
    );
}

/// Settings → Storage's Manage follows a link that opens this page with its databases listed
/// to manage, without naming this crate.
#[gpui_kit::test]
fn databases_to_manage_open_here_through_a_link(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = Started::scripted(cx);
    let shell = app.with_window(|window, cx| {
        let page = cx.new(|cx| DatabasePage::new(window, cx));
        let shell = Rc::new(kchess_ui_nav::testing::OnlyPage::of(page));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        shell
    });
    assert!(!app.with_window(|window, cx| window.has_active_dialog(cx)));
    app.with_window(|window, cx| kchess_ui_nav::link::follow(Link::ManageDatabases, window, cx));
    assert!(app.with_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(*shell.opened.borrow(), ["Database:ManageDatabases"]);
}

/// Insights' pawn structures follow a link that opens this page on a database's games of a
/// player that reach the structure, with More filters open to show it.
#[gpui_kit::test]
fn games_with_a_structure_open_here_through_a_link(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = Started::scripted(cx);
    let (page, shell) = app.with_window(|window, cx| {
        let page = cx.new(|cx| DatabasePage::new(window, cx));
        let shell = Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        (page, shell)
    });
    let link = Link::GamesWithStructure {
        database: "own".into(),
        player: "alice".into(),
        structure: GameDbStructure::Carlsbad,
    };
    app.with_window(|window, cx| kchess_ui_nav::link::follow(link.clone(), window, cx));
    let shown = app.with_window(|_, cx| {
        let page = page.read(cx);
        (page.database.clone(), page.structure, page.more)
    });
    assert_eq!(
        shown,
        (Some("own".into()), Some(GameDbStructure::Carlsbad), true)
    );
    assert_eq!(*shell.opened.borrow(), [format!("Database:{link:?}")]);
}

/// Two games guessed one after the other: only the later opens on Guess the move, whichever
/// PGN the core reads first. Game A asked for, then game B, opened B and then A.
#[gpui_kit::test]
fn only_the_game_guessed_last_opens(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::GameDbGame>(|call| Ok(format!("game {}", call.game.0)));
    let (page, shell) = app.with_window(|window, cx| {
        let page = cx.new(|cx| DatabasePage::new(window, cx));
        let shell = Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        (page, shell)
    });
    app.cx().run_until_parked();
    let held = script.hold::<calls::GameDbGame>();
    let row = |id: u64| game(id, "A", "B", GameResult::WhiteWins);
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            page.database = Some("db".into());
            page.guess(&row(1), window, cx);
            page.guess(&row(2), window, cx);
        })
    });
    app.cx().run_until_parked();
    held.release_one(1);
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    let guessed: Vec<String> = shell
        .opened
        .borrow()
        .iter()
        .filter(|opened| opened.starts_with("Practice:"))
        .cloned()
        .collect();
    assert_eq!(
        guessed,
        [r#"Practice:GuessMoves { pgn: "game 2", side: Some(White) }"#]
    );
}

#[gpui_kit::test]
fn the_filters_are_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![tata()]);
    page.update(|page, window, cx| {
        page.player_input
            .update(cx, |input, cx| input.set_value("Carlsen", window, cx));
        page.load(cx);
    });
    choose(&mut page, "Player's side", 1);
    choose(&mut page, "Rating", 2);
    let asked = page.searched();
    assert_eq!(
        (asked.player.as_deref(), asked.side, asked.min_elo),
        (Some("Carlsen"), Some(GameDbSide::White), Some(2200))
    );
    let kept = page.read_with(|_, cx| super::stored(cx)).filters;
    assert_eq!(kept.get("player").map(String::as_str), Some("Carlsen"));
    assert_eq!(kept.get("speed"), None, "a filter left unset is not kept");

    page.driver.reopen(Some(size()), DatabasePage::new);
    page.show();
    let asked = page.searched();
    assert_eq!(
        (asked.player.as_deref(), asked.side, asked.min_elo),
        (Some("Carlsen"), Some(GameDbSide::White), Some(2200))
    );
    assert_eq!(page.typed(|page| page.player_input.clone()), "Carlsen");
}
