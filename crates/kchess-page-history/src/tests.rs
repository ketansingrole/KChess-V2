//! The History page over a scripted core, in a shell holding only it: the games played here
//! listed, filtered, searched, paged, opened and gone through, exported, analysed and deleted;
//! the synced online games filtered, paged, opened, reviewed and bookmarked; the account's
//! bookmarks and imported games; and each list's errors and empty states. Then the rules beside
//! the views: filters, pages, a game's details and its PGN. The app's end-to-end tests
//! (`apps/gpui/src/e2e/history.rs`) drive the same over a real core.

use std::sync::{Arc, Mutex};

use gpui_kit::{AppContext as _, Pixels};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, ChesscomAccount, GamePage, GamePageQuery, GameResultFilter, Keyed, Library,
    LichessGame, ProfileArea, Reply, ReviewSummary, UploadedGame, UsageReport,
};
use kchess_ui_app::played::PlayedHandle;
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

use super::{
    Action, Filter, HistoryPage, PlayedGame, Source, date_header, details, filters, move_count,
    neighbour_at, page_count, pgn, time_label,
};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// A game played here: `source` ("computer", "board" or "clock"), between `white` and `black`,
/// ending `result`, started `started` ms after the epoch, of `moves` (UCI).
fn played(
    id: &str,
    source: &str,
    (white, black): (&str, &str),
    result: &str,
    started: u64,
    moves: &[&str],
) -> PlayedGame {
    serde_json::from_value(json!({
        "id": id, "source": source, "white": white, "black": black, "result": result,
        "finished": true, "reason": if result == "*" { "Abandoned" } else { "Checkmate" },
        "startedAt": started, "updatedAt": started, "timeControl": "300+3", "moves": moves,
        "setup": { "variant": "standard", "fen": START },
    }))
    .expect("a played game")
}

const ITALIAN: [&str; 5] = ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"];
const SICILIAN: [&str; 2] = ["e2e4", "c7c5"];

/// Games against the computer, newest first: a win, a loss, a draw, one left unfinished and one
/// still on.
fn computer_games() -> Vec<PlayedGame> {
    let mut on = played("on", "computer", ("You", "Stockfish 1"), "*", 10, &SICILIAN);
    on.finished = false;
    vec![
        played(
            "won",
            "computer",
            ("You", "Stockfish 5"),
            "1-0",
            50,
            &ITALIAN,
        ),
        played("lost", "computer", ("Komodo", "You"), "1-0", 40, &SICILIAN),
        played(
            "drawn",
            "computer",
            ("You", "Stockfish 3"),
            "1/2-1/2",
            30,
            &SICILIAN,
        ),
        played(
            "left",
            "computer",
            ("You", "Stockfish 8"),
            "*",
            20,
            &SICILIAN,
        ),
        on,
    ]
}

/// Games over the board, newest first: White won, a clock session, Black won.
fn board_games() -> Vec<PlayedGame> {
    let mut clock = played("clock", "clock", ("Top", "Bottom"), "*", 20, &[]);
    clock.clock_summary = Some("Bottom: 3 moves".into());
    vec![
        played("ann", "board", ("Ann", "Bo"), "1-0", 30, &ITALIAN),
        clock,
        played("cy", "board", ("Cy", "Di"), "0-1", 10, &SICILIAN),
    ]
}

/// A synced game of `account`'s, as White, against `opponent`, as its list row has it (no PGN).
fn lichess(id: &str, account: &str, opponent: &str, winner: Option<&str>) -> LichessGame {
    let mut game = json!({
        "id": id, "account": account, "opponent": opponent, "color": "white",
        "createdAt": 0, "lastMoveAt": 0, "rated": true, "speed": "blitz", "perf": "blitz",
        "status": "mate", "moves": "e4 e5 Nf3 Nc6",
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    serde_json::from_value(game).expect("a Lichess game")
}

const LICHESS_PGN: &str = "[White \"alice\"]\n[Black \"bob\"]\n\n1. e4 e5 2. Nf3 Nc6 *";

fn account(username: &str, connected: bool) -> Account {
    Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

/// The core's side: the accounts and synced games it holds, and the pages of them asked for.
#[derive(Clone, Default)]
struct Core {
    accounts: Arc<Mutex<Vec<Account>>>,
    /// The Chess.com players whose games are synced.
    chesscom: Arc<Mutex<Vec<ChesscomAccount>>>,
    synced: Arc<Mutex<Vec<LichessGame>>>,
    /// The games the filters match, every page; `synced`'s length when `None`.
    total: Arc<Mutex<Option<i64>>>,
    pages: Arc<Mutex<Vec<GamePageQuery>>>,
}

impl Core {
    fn data(&self) -> AppData {
        AppData {
            settings: kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core,
            accounts: self.accounts.lock().expect("the accounts").clone(),
            game_count: self.synced.lock().expect("the games").len() as i64,
        }
    }

    fn page(&self, query: GamePageQuery) -> GamePage {
        self.pages.lock().expect("the pages").push(query);
        let games = self.synced.lock().expect("the games").clone();
        let total = self
            .total
            .lock()
            .expect("the total")
            .unwrap_or(games.len() as i64);
        GamePage { games, total }
    }

    fn set_total(&self, total: i64) {
        *self.total.lock().expect("the total") = Some(total);
    }
}

/// The page as its tests drive it, the analysis board it opens games on, and the core.
struct History {
    driver: PageWindow<HistoryPage>,
    board: RecordingBoard,
    core: Core,
}

impl std::ops::Deref for History {
    type Target = PageWindow<HistoryPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for History {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

fn summary() -> ReviewSummary {
    serde_json::from_value(json!({
        "key": "k", "source": "local", "complete": true,
        "white": { "accuracy": 87, "inaccuracy": 0, "mistake": 0, "blunder": 1 },
        "black": { "accuracy": 60, "inaccuracy": 2, "mistake": 1, "blunder": 0 },
    }))
    .expect("a review summary")
}

/// The page shown over a scripted core: `games` played here, the accounts `accounts` and the
/// synced games `synced`, the first of each page reviewed and every write taken.
fn open(
    cx: &mut gpui_kit::TestAppContext,
    games: Vec<PlayedGame>,
    accounts: Vec<Account>,
    synced: Vec<LichessGame>,
) -> History {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *core.accounts.lock().expect("the accounts") = accounts;
    *core.synced.lock().expect("the games") = synced;
    let (read, players, paged) = (core.clone(), core.clone(), core.clone());
    script
        .on::<calls::LoadData>(move |_| Ok(read.data()))
        .answer::<calls::Usage>(UsageReport::default())
        .on::<calls::ChesscomAccounts>(move |_| {
            Ok(players.chesscom.lock().expect("the players").clone())
        })
        .answer::<calls::LoginChecks>(Vec::new())
        .answer::<calls::AccountEmail>(Reply::NeedsReconnect)
        .answer::<calls::AccountKid>(Reply::NeedsReconnect)
        .on::<calls::GamePage>(move |call| Ok(paged.page(call.query)))
        .on::<calls::ReviewSummaries>(|call| {
            let mut summaries = Keyed::default();
            if let Some(id) = call.ids.0.first() {
                summaries.insert(id.clone(), summary());
            }
            Ok(summaries)
        })
        .answer::<calls::GamePgn>(Some(LICHESS_PGN.to_string()))
        .answer::<calls::SaveArchivedGame>(())
        .answer::<calls::RemoveArchivedGame>(())
        .answer::<calls::SetViewPreference>(());
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        kchess_ui_app::played::init(
            &Library {
                games,
                ..Default::default()
            },
            cx,
        );
        script.changed_elsewhere(cx, vec![ProfileArea::Accounts]);
        board
    });
    app.cx().run_until_parked();
    let driver = PageWindow::open(app, script, size(), HistoryPage::new);
    let mut page = History {
        driver,
        board,
        core,
    };
    page.show();
    page
}

impl History {
    /// The rows listed, by their accessible names, top to bottom: the games played here as
    /// "White vs Black", the synced and bookmarked ones as "Game against …".
    fn listed(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .iter()
                .filter(|element| {
                    // The row itself, not the buttons in it.
                    let last = format!("{:?}", element.path().last());
                    [
                        "history-row",
                        "lichess-game",
                        "history-bookmark",
                        "history-imported",
                    ]
                    .iter()
                    .any(|row| last.contains(&format!("\"{row}\"")))
                })
                .filter_map(|element| element.label().map(str::to_string))
                .collect()
        })
    }

    /// The id of the game played here that is open.
    fn open_game(&mut self) -> Option<String> {
        self.read(|page| page.open.as_ref().map(|(game, _)| game.id.clone()))
    }

    /// The id of the synced game that is open.
    fn open_lichess(&mut self) -> Option<String> {
        self.read(|page| page.lichess.open.as_ref().map(|(game, _)| game.id.clone()))
    }

    /// The move the open game's board shows.
    fn ply(&mut self) -> usize {
        self.read_with(|page, cx| {
            let (_, replay) = page.open.as_ref().expect("a game open");
            replay.read(cx).ply()
        })
    }

    fn message(&mut self) -> Option<String> {
        self.read(|page| page.message.as_ref().map(ToString::to_string))
    }

    /// The page of synced games asked for last.
    fn asked(&self) -> GamePageQuery {
        self.core
            .pages
            .lock()
            .expect("the pages")
            .last()
            .cloned()
            .expect("a page asked for")
    }

    fn played_ids(&mut self) -> Vec<String> {
        self.read_with(|_, cx| {
            cx.global::<PlayedHandle>()
                .0
                .read(cx)
                .games()
                .iter()
                .map(|game| game.id.clone())
                .collect()
        })
    }

    /// Remove the games `ids` from those played, as another window would.
    fn remove_played(&mut self, ids: &[&'static str]) {
        let ids = ids.to_vec();
        self.in_window(move |_, cx| {
            let played = cx.global::<PlayedHandle>().0.clone();
            played.update(cx, |played, cx| {
                for id in ids {
                    played.remove(id, cx);
                }
            });
        });
    }

    /// The accounts are `accounts` now, as after a sign-in or sign-out elsewhere.
    fn set_accounts(&mut self, accounts: Vec<Account>) {
        *self.core.accounts.lock().expect("the accounts") = accounts;
        let script = self.script.clone();
        self.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    }

    /// Scroll the list to its end, where its pager is.
    fn scroll_to_end(&mut self) {
        self.drawn(|window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            let down = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(-5000.),
            ));
            window.scroll(("history-row", 0usize), down, cx);
        });
        self.settle();
    }

    /// Let a notification's sliding in end.
    fn after_animations(&mut self) {
        self.wait(std::time::Duration::from_secs(1));
    }

    fn source(&mut self) -> Source {
        self.read(|page| page.source)
    }

    fn actions(&mut self) -> Vec<Action> {
        self.read_with(|page, cx| page.actions(cx))
    }

    /// Choose the item `down` places under the one chosen in the select named `label`, by keys.
    fn choose(&mut self, label: &str, down: usize) {
        self.click_label(label);
        for _ in 0..down {
            self.press("down");
        }
        self.press("enter");
    }
}

// The games played here.

// The synced online games.

// The account's bookmarks and imported games.

// The rules beside the views.

/// A saved game of `source` with `id`, the rest as given in `fields`.
fn saved(id: &str, source: &str, fields: serde_json::Value) -> PlayedGame {
    let mut game = json!({
        "id": id, "source": source, "white": "Ann", "black": "Bo", "result": "1-0",
        "finished": true, "reason": "Checkmate", "startedAt": 1, "updatedAt": 2,
        "timeControl": "-", "moves": ["e2e4", "e7e5"],
        "setup": { "variant": "standard", "fen": START },
    });
    if let (Some(game), serde_json::Value::Object(fields)) = (game.as_object_mut(), fields) {
        game.extend(fields);
    }
    serde_json::from_value(game).expect("a played game")
}

#[test]
fn a_saved_games_pgn_names_its_kind_and_its_clock() {
    let computer = saved(
        "g",
        "computer",
        json!({ "timeControl": "300+3 / 300+3", "startedAt": 0 }),
    );
    let text = pgn(&computer).expect("the PGN");
    assert!(text.contains("[Event \"KChess computer game\"]"), "{text}");
    assert!(text.contains("[TimeControl \"300+3\"]"), "{text}");
    assert!(text.contains("[Date \"1970.01.01\"]"), "{text}");
    assert!(text.contains("[Termination \"Checkmate\"]"), "{text}");
    assert!(!text.contains("WhiteTimeControl"), "{text}");
}

#[test]
fn a_split_clock_is_written_for_each_side() {
    let odds = saved("g", "board", json!({ "timeControl": "180+2 / 600+2" }));
    let text = pgn(&odds).expect("the PGN");
    assert!(
        text.contains("[Event \"KChess over-the-board game\"]"),
        "{text}"
    );
    assert!(text.contains("[TimeControl \"-\"]"), "{text}");
    assert!(text.contains("[WhiteTimeControl \"180+2\"]"), "{text}");
    assert!(text.contains("[BlackTimeControl \"600+2\"]"), "{text}");
}

#[test]
fn an_unfinished_games_pgn_is_unterminated() {
    let on = saved("g", "board", json!({ "result": "*", "finished": false }));
    let text = pgn(&on).expect("the PGN");
    assert!(text.contains("[Termination \"unterminated\"]"), "{text}");
}

