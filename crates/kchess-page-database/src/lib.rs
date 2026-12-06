//! The Database page: the games of a game database on this computer, searched by player, side,
//! event, years, rating, result and position, a page at a time, newest, oldest or best rated
//! first; each opened on the analysis board. PGN files, or zip and 7z archives of them, are imported here
//! (picked or dropped), a player's games downloaded from Lichess or Chess.com to prepare against
//! them (`player`), and a database renamed or deleted.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

use kchess_ui::{icon, theme};
use kchess_ui_app::prefs::{self, ViewPreference};
use kchess_ui_app::{core, loading};
use kchess_ui_board::{live_game, widgets};
use kchess_ui_data::game_db;

mod event;
mod lichess;
mod manage;
mod merge;
mod player;
mod report;
use kchess_ui_data::database_target as target;
mod draw;
mod follow;
mod games;
mod search;
mod tidy;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::SelectState;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::types::{
    DatabasePreferences, GameDbQuery, GameDbResult, GameDbRow, GameDbSide, GameDbSort,
    GameDbStructure, Speed,
};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{ActionInfo, Page, PageAction, PageView};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};

use crate::game_db::GameDbHandle;
use crate::live_game::Refused;
use crate::loading::Loading;
use crate::theme::{Palette, radii};
use crate::widgets::Choice;
use search::{choices, sort_key, sort_of};

const PAGE_SIZES: [usize; 4] = [20, 50, 100, 200];
const SIDES: [(&str, &str); 3] = [
    ("either", "Either side"),
    ("white", "As White"),
    ("black", "As Black"),
];
const RATINGS: [(&str, &str); 6] = [
    ("0", "Any rating"),
    ("2000", "Both 2000+"),
    ("2200", "Both 2200+"),
    ("2400", "Both 2400+"),
    ("2600", "Both 2600+"),
    ("2700", "Both 2700+"),
];
const SORTS: [(&str, &str); 3] = [
    ("newest", "Newest first"),
    ("oldest", "Oldest first"),
    ("rating", "Best rated first"),
];
const RESULTS: [&str; 4] = ["All", "White won", "Draws", "Black won"];
const SPEEDS: [(&str, &str); 7] = [
    ("any", "Any speed"),
    ("ultraBullet", "UltraBullet"),
    ("bullet", "Bullet"),
    ("blitz", "Blitz"),
    ("rapid", "Rapid"),
    ("classical", "Classical"),
    ("correspondence", "Correspondence"),
];
const STRUCTURES: [(&str, &str); 6] = [
    ("any", "Any structure"),
    (
        "isolatedQueenPawn",
        GameDbStructure::IsolatedQueenPawn.label(),
    ),
    ("hangingPawns", GameDbStructure::HangingPawns.label()),
    ("carlsbad", GameDbStructure::Carlsbad.label()),
    ("maroczyBind", GameDbStructure::MaroczyBind.label()),
    ("stonewall", GameDbStructure::Stonewall.label()),
];
/// The most moves a moves field takes.
const MOST_MOVES: u32 = 600;
/// The broadcast games: Lichess's broadcast archive, some 770 MB to download in all (2026-11).
const MASTERS_LABEL: &str = "Broadcast games · 770 MB";
const MASTERS_BYTES: u64 = 770 * 1024 * 1024;
/// TCEC's engine games: its compact release, some 27 MB to download (2026-06).
const TCEC_LABEL: &str = "Engine games · 27 MB";
const TCEC_BYTES: u64 = 27 * 1024 * 1024;
/// Below this width the table keeps the players and the result.
const NARROW: Pixels = px(720.);

/// What the page keeps between runs: the database shown, the order and the page size.
fn stored(cx: &App) -> DatabasePreferences {
    prefs::get(cx).database.clone().unwrap_or_default()
}

fn store(cx: &mut App, change: impl FnOnce(&mut DatabasePreferences)) {
    let mut kept = stored(cx);
    change(&mut kept);
    prefs::keep(cx, ViewPreference::Database(Some(kept)));
}

pub struct DatabasePage {
    focus: FocusHandle,
    /// The database shown; the first listed when the one kept is gone.
    database: Option<String>,
    /// The databases the picker lists (id, name), to fill it only when they change.
    listed: Vec<(String, String)>,
    /// The games count and last change of the database the games shown were read from: when
    /// either changes (games added, deleted or replaced), the page is read again.
    read_from: Option<(u64, i64)>,
    database_select: Entity<SelectState<Vec<Choice>>>,
    player_input: Entity<InputState>,
    side_select: Entity<SelectState<Vec<Choice>>>,
    event_input: Entity<InputState>,
    from_input: Entity<InputState>,
    to_input: Entity<InputState>,
    rating_select: Entity<SelectState<Vec<Choice>>>,
    /// The filters that replay each game, shown under the others.
    more: bool,
    min_moves_input: Entity<InputState>,
    max_moves_input: Entity<InputState>,
    speed_select: Entity<SelectState<Vec<Choice>>>,
    material_input: Entity<InputState>,
    pieces_input: Entity<InputState>,
    structure_select: Entity<SelectState<Vec<Choice>>>,
    speed: Option<Speed>,
    structure: Option<GameDbStructure>,
    sort_select: Entity<SelectState<Vec<Choice>>>,
    size_select: Entity<SelectState<Vec<Choice>>>,
    side: GameDbSide,
    min_elo: Option<u32>,
    sort: GameDbSort,
    result: Option<GameDbResult>,
    /// Only the games that reached this position (a FEN), from the analysis board.
    position: Option<String>,
    page: usize,
    page_size: usize,
    games: Vec<GameDbRow>,
    total: usize,
    /// `gameDbGames`'s load: answers to an earlier page or filter are dropped.
    loading: Loading,
    /// The search last sent, until it failed: typing that leaves it as it was (a year half
    /// typed) does not send it again.
    asked: Option<GameDbQuery>,
    /// Typing's wait for it to settle (`player_search::SEARCH_WAIT`), replaced at each key.
    typing: Option<Task<()>>,
    /// Its games were refused while help was held back: listed once it is lent.
    refused: Refused,
    /// The game asked for last to guess the moves of, until it opens: replaced, an earlier one
    /// asked for answers to no one. Game A asked for, then game B, once opened B and then A.
    guessing: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl DatabasePage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kept = stored(cx);
        let sort = sort_of(kept.sort.as_deref().unwrap_or("newest"));
        let page_size = kept
            .page_size
            .filter(|size| PAGE_SIZES.contains(size))
            .unwrap_or(PAGE_SIZES[0]);
        let database_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let side_select = cx.new(|cx| SelectState::new(choices(&SIDES), None, window, cx));
        let rating_select = cx.new(|cx| SelectState::new(choices(&RATINGS), None, window, cx));
        let sort_select = cx.new(|cx| SelectState::new(choices(&SORTS), None, window, cx));
        let sizes: Vec<Choice> = PAGE_SIZES
            .iter()
            .map(|size| Choice::new(size.to_string(), format!("{size} per page")))
            .collect();
        let size_select = cx.new(|cx| SelectState::new(sizes, None, window, cx));
        let speed_select = cx.new(|cx| SelectState::new(choices(&SPEEDS), None, window, cx));
        let structure_select =
            cx.new(|cx| SelectState::new(choices(&STRUCTURES), None, window, cx));
        for (select, value) in [
            (&side_select, "either".to_string()),
            (&rating_select, "0".to_string()),
            (&speed_select, "any".to_string()),
            (&structure_select, "any".to_string()),
            (&sort_select, sort_key(sort).to_string()),
            (&size_select, page_size.to_string()),
        ] {
            select.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(value), window, cx)
            });
        }
        let field = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let player_input = field("Player", window, cx);
        let event_input = field("Event", window, cx);
        let from_input = field("From year", window, cx);
        let to_input = field("To year", window, cx);
        let min_moves_input = field("Min moves", window, cx);
        let max_moves_input = field("Max moves", window, cx);
        let material_input = field("Material, e.g. R vs B", window, cx);
        let pieces_input = field("Pieces, e.g. Nd5 vs e6", window, cx);
        let mut page = DatabasePage {
            focus: cx.focus_handle(),
            database: kept.database,
            listed: Vec::new(),
            read_from: None,
            asked: None,
            typing: None,
            database_select,
            player_input,
            side_select,
            event_input,
            from_input,
            to_input,
            rating_select,
            more: false,
            min_moves_input,
            max_moves_input,
            speed_select,
            material_input,
            pieces_input,
            structure_select,
            speed: None,
            structure: None,
            sort_select,
            size_select,
            side: GameDbSide::Either,
            min_elo: None,
            sort,
            result: None,
            position: None,
            page: 0,
            page_size,
            games: Vec::new(),
            total: 0,
            loading: Loading::default(),
            refused: Refused::default(),
            guessing: None,
            _subscriptions: Vec::new(),
        };
        page._subscriptions = page.subscribe(window, cx);
        page.sync_databases(window, cx);
        page
    }
}

impl Focusable for DatabasePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DatabasePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let narrow = window.viewport_size().width < NARROW;
        let databases = self.databases(cx).len();
        let busy = cx.global::<GameDbHandle>().0.read(cx).busy(cx);
        // The database's own row sits under the downloads, so the downloads stay put when a
        // database is listed after the page first draws ("Your games" is built as games sync).
        let chosen = (databases > 0).then(|| self.render_chosen(busy, cx, &palette));
        // Import is the page's main action; the downloads share one menu beside it, their sizes
        // in their names, so the row keeps three weights rather than five equal buttons.
        let downloads = self.render_downloads(busy, cx, &palette);
        let header = v_flex().gap(px(12.)).child(downloads).children(chosen);
        let body = if databases == 0 {
            // Drawn as the place a file goes, which is what it asks for.
            v_flex()
                .id("database-empty")
                .test_support()
                .py(px(30.))
                .px(px(20.))
                .rounded(radii::BOX)
                .border_2()
                .border_dashed()
                .border_color(palette.border)
                .child(widgets::empty_state(
                    icon("database"),
                    "No game databases",
                    Some("Drop a PGN file here".into()),
                    &palette,
                ))
                .into_any_element()
        } else {
            self.render_games(narrow, cx, &palette)
        };
        div()
            .id("database-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(px(16.))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .px(side_padding(window))
                    .child(header)
                    .child(body),
            )
    }
}

/// What the page offers to Quick Pick and the menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Import,
    Player,
    Lichess,
    Masters,
    Tcec,
    Manage,
    ClearFilters,
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Import => ActionInfo::new(
                "database:import",
                "Import PGN",
                "import",
                "pgn file games database",
            ),
            Action::Player => ActionInfo::new(
                "database:player",
                "Download a player's games",
                "user",
                "opponent prepare preparation lichess chess.com scout",
            ),
            Action::Lichess => ActionInfo::new(
                "database:lichess",
                "Download strong Lichess games",
                "download",
                "lichess rated month elite strong rating 2400 games",
            ),
            Action::Masters => ActionInfo::new(
                "database:masters",
                "Download broadcast games",
                "download",
                "masters broadcasts otb grandmaster update",
            ),
            Action::Tcec => ActionInfo::new(
                "database:tcec",
                "Download engine games",
                "download",
                "tcec engines stockfish leela computer championship update",
            ),
            Action::Manage => ActionInfo::new(
                "database:manage",
                "Manage game databases",
                "hard-drive",
                "storage disk space size delete free",
            ),
            Action::ClearFilters => {
                ActionInfo::new("database:clear", "Clear filters", "x", "reset all")
            }
        }
    }
}

impl PageView for DatabasePage {
    const INFO: kchess_ui_nav::page::PageInfo = kchess_ui_nav::page::PageInfo {
        page: Page::Database,
        label: "Game database",
        short: "Database",
        icon: "database",
        group: Some(kchess_ui_nav::page::NavGroup::Review),
        keywords: "games search pgn import masters chessbase",
    };

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        DatabasePage::new(window, cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::GamesAt(fen) => self.show_position(fen, window, cx),
            Link::GamesWithStructure {
                database,
                player,
                structure,
            } => self.show_structure(database, player, structure, window, cx),
            Link::ManageDatabases => manage::open(window, cx),
            _ => {}
        }
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.player_input.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let mut actions = Vec::new();
        if !cx.global::<GameDbHandle>().0.read(cx).busy(cx) {
            actions.push(Action::Import);
            actions.push(Action::Player);
            actions.push(Action::Lichess);
            actions.push(Action::Masters);
            actions.push(Action::Tcec);
        }
        actions.push(Action::Manage);
        if self.filtered(cx) {
            actions.push(Action::ClearFilters);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        match action {
            Action::Import => game_db::choose_and_import(window, cx),
            Action::Player => player::open(None, window, cx),
            Action::Lichess => lichess::open(None, window, cx),
            Action::Masters => install_masters(window, cx),
            Action::Tcec => install_tcec(window, cx),
            Action::Manage => manage::open(window, cx),
            Action::ClearFilters => {
                this.update(cx, |page, cx| page.clear_filters(window, cx));
            }
        }
    }
}

/// Opens game `row` of database `database` on the analysis board.
pub(crate) fn open_game(database: String, row: &GameDbRow, window: &mut Window, cx: &mut App) {
    open_game_by_id(
        database,
        row.id,
        row.white.clone(),
        row.black.clone(),
        window,
        cx,
    );
}

/// Opens game `game` of database `database`, between `white` and `black`, on the analysis board.
fn open_game_by_id(
    database: String,
    game: u64,
    white: String,
    black: String,
    window: &mut Window,
    cx: &mut App,
) {
    kchess_ui_board::analysis::open_database_game(database, game, white, black, window, cx);
}

/// The Database page with the table of game `game`'s event `event` from database `database`
/// (the screenshots, which are taken on macOS).
#[cfg(all(feature = "test-support", target_os = "macos"))]
pub fn event_table(database: String, game: u64, event: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<DatabasePage>(window, cx, move |_, window, cx| {
        event::open(cx.entity().downgrade(), database, game, event, window, cx)
    });
}

/// Import a PGN file dropped on the Database page, once the disk has room for it.
pub fn import_dropped(path: std::path::PathBuf, window: &mut Window, cx: &mut App) {
    game_db::import_with_room(path, window, cx);
}

/// Download the broadcast games (or their newer months), once the disk has room for them.
pub(crate) fn install_masters(window: &mut Window, cx: &mut App) {
    game_db::with_room(
        Some(MASTERS_BYTES),
        "Download anyway",
        window,
        cx,
        |_, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| db.install_masters(cx));
        },
    );
}

/// Download TCEC's engine games, once the disk has room for them.
pub(crate) fn install_tcec(window: &mut Window, cx: &mut App) {
    game_db::with_room(Some(TCEC_BYTES), "Download anyway", window, cx, |_, cx| {
        let db = cx.global::<GameDbHandle>().0.clone();
        db.update(cx, |db, cx| db.install_tcec(cx));
    });
}

#[cfg(test)]
mod tests {
    use super::DatabasePage;
    use gpui_kit::AppContext as _;
    use kchess_ui_nav::link::Link;

    /// Another page's "Games with this position" (the analysis board's) follows a link that
    /// opens this page on the games that reached the position, without naming this crate.
    #[gpui_kit::test]
    fn games_at_a_position_open_here_through_a_link(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let (page, shell) = app.with_window(|window, cx| {
            let page = cx.new(|cx| DatabasePage::new(window, cx));
            let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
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
        use gpui_kit::component::WindowExt as _;
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let shell = app.with_window(|window, cx| {
            let page = cx.new(|cx| DatabasePage::new(window, cx));
            let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page));
            cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
            shell
        });
        assert!(!app.with_window(|window, cx| window.has_active_dialog(cx)));
        app.with_window(|window, cx| {
            kchess_ui_nav::link::follow(Link::ManageDatabases, window, cx)
        });
        assert!(app.with_window(|window, cx| window.has_active_dialog(cx)));
        assert_eq!(*shell.opened.borrow(), ["Database:ManageDatabases"]);
    }

    /// Insights' pawn structures follow a link that opens this page on a database's games of a
    /// player that reach the structure, with More filters open to show it.
    #[gpui_kit::test]
    fn games_with_a_structure_open_here_through_a_link(cx: &mut gpui_kit::TestAppContext) {
        use kchess_contracts::types::GameDbStructure;
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let (page, shell) = app.with_window(|window, cx| {
            let page = cx.new(|cx| DatabasePage::new(window, cx));
            let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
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
        use kchess_contracts::calls;
        use kchess_contracts::types::GameDbRow;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.on::<calls::GameDbGame>(|call| Ok(format!("game {}", call.game.0)));
        let (page, shell) = app.with_window(|window, cx| {
            let page = cx.new(|cx| DatabasePage::new(window, cx));
            let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
            cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
            (page, shell)
        });
        app.cx().run_until_parked();
        let held = script.hold::<calls::GameDbGame>();
        let row = |id: u64| GameDbRow {
            id,
            white: "A".into(),
            black: "B".into(),
            white_elo: None,
            black_elo: None,
            result: kchess_contracts::types::GameResult::WhiteWins,
            event: None,
            site: None,
            date: None,
            round: None,
            eco: None,
            opening: None,
            plies: 2,
        };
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
}
