//! The Home page over a scripted core, in a shell holding only it: the board's card with the game
//! left unfinished, the last game or a new one; the places to start; today's practice; the recent
//! games; connecting Lichess; and the activity of the account shown, a Lichess account's or a
//! Chess.com player's, with its ratings, its games, its sync and its failures. The app's
//! end-to-end tests (`apps/gpui/src/e2e/history.rs`, `chesscom.rs`, `practice.rs`) drive the same
//! over a real core.

use std::time::Duration;

use gpui_kit::{Pixels, px};
use serde_json::json;

use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, CachedProfile, ChesscomAccount, ConnectedLichess, GameLibraryOverview,
    GamePage, Library, LichessGame, LichessUser, PlayedGame, ProfileArea, PuzzleCard, RunCard,
    SessionDocument,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::{PageAction as _, PageView as _};

use super::{Action, HomePage, TILE, arrangement, game_detail, game_label, newest};

/// Home as its tests drive it.
type Home = PageWindow<HomePage>;

/// The usual start position.
const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn game(id: &str, source: &str, variant: &str, started_at: u64) -> PlayedGame {
    serde_json::from_value(json!({
        "id": id, "source": source, "white": "Ann", "black": "Bo",
        "result": "1-0", "finished": true, "reason": "-", "startedAt": started_at,
        "updatedAt": started_at, "timeControl": "-", "moves": ["e2e4", "e7e5", "g1f3"],
        "setup": { "variant": variant, "fen": START },
    }))
    .expect("a played game")
}

/// A game you played against the computer, as Black.
fn against_the_computer(id: &str, started_at: u64) -> PlayedGame {
    serde_json::from_value(json!({
        "id": id, "source": "computer", "white": "Stockfish", "black": "You",
        "result": "0-1", "finished": true, "reason": "-", "startedAt": started_at,
        "updatedAt": started_at, "timeControl": "-", "moves": ["e2e4", "e7e5"],
        "setup": { "variant": "standard", "fen": START },
    }))
    .expect("a played game")
}

/// The accounts the core keeps: `(name, signed in)`.
fn app_data(accounts: &[(&str, bool)]) -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core,
        accounts: accounts
            .iter()
            .map(|(username, connected)| Account {
                username: (*username).to_string(),
                connected: *connected,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect(),
        game_count: 0,
    }
}

/// What a fresh profile's core answers: no account, no unfinished game, nothing due.
fn fresh_profile(script: &Script) {
    script
        .answer::<calls::LoadData>(app_data(&[]))
        .answer::<calls::Usage>(Default::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::LoginChecks>(Vec::new())
        .answer::<calls::Session>(None)
        .answer::<calls::PracticeLibrary>(Library::default())
        .answer::<calls::RunSchedule>(Vec::new())
        .answer::<calls::PuzzleSchedule>(Vec::new())
        .answer::<calls::SetViewPreference>(());
}

/// A synced game of `account`'s against `opponent`.
fn lichess_game(id: &str, account: &str, opponent: &str) -> LichessGame {
    serde_json::from_value(json!({
        "id": id, "account": account, "opponent": opponent, "color": "white",
        "createdAt": 1_700_000_000_000_i64, "lastMoveAt": 1_700_000_600_000_i64, "rated": true,
        "speed": "blitz", "perf": "blitz", "status": "mate", "winner": "white",
        "moves": "e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#",
    }))
    .expect("a synced game")
}

/// A Lichess profile with Blitz at `blitz` and Rapid at 1700, and 1200 games played.
fn profile(blitz: i64) -> LichessUser {
    serde_json::from_value(json!({
        "username": "alice",
        "perfs": {
            "blitz": { "rating": blitz, "games": 900, "prog": 12 },
            "rapid": { "rating": 1700, "games": 300, "prog": -5 },
            "puzzle": { "rating": 2000, "games": 40 },
        },
        "count": { "all": 1200, "win": 600, "loss": 500, "draw": 100 },
    }))
    .expect("a profile")
}

/// The core keeps `games` synced for a Lichess account, the profile saved last time with Blitz
/// at 1500, and Lichess answers it with Blitz at 1510.
fn lichess_activity(script: &Script, games: Vec<LichessGame>) {
    let total = i64::try_from(games.len()).expect("a count");
    script
        .answer::<calls::GameLibraryOverview>(GameLibraryOverview {
            by_account: Default::default(),
            versus: Default::default(),
        })
        .answer::<calls::GamePage>(GamePage { games, total })
        .answer::<calls::GameRatingHistory>(Vec::new())
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: Some(profile(1500)),
            rating_history: Some(Vec::new()),
            profile_fetched_at: None,
        })
        .answer::<calls::Profile>(profile(1510))
        .answer::<calls::RatingHistory>(Vec::new());
}

/// Alice is signed in to Lichess and plays online.
fn signed_in(script: &Script) {
    script
        .answer::<calls::LoadData>(app_data(&[("alice", true)]))
        .answer::<calls::AccountEmail>(kchess_contracts::types::Reply::Done(String::new()))
        .answer::<calls::AccountKid>(kchess_contracts::types::Reply::Done(false));
}

fn wide() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(px(1400.), px(1000.))
}

/// Home in a window of `size`, over a scripted core answering as a fresh profile, then as `setup`
/// says, with `games` played here; shown, as the sidebar shows it.
fn open_sized(
    cx: &mut gpui_kit::TestAppContext,
    size: gpui_kit::Size<Pixels>,
    games: Vec<PlayedGame>,
    setup: impl FnOnce(&Script),
) -> Home {
    let (mut app, script) = Started::scripted(cx);
    fresh_profile(&script);
    setup(&script);
    app.with_window(|_, cx| {
        let library = Library {
            games,
            ..Default::default()
        };
        kchess_ui_app::played::init(&library, cx);
    });
    let mut home = PageWindow::open(app, script, size, HomePage::new);
    home.show();
    home
}

fn open(
    cx: &mut gpui_kit::TestAppContext,
    games: Vec<PlayedGame>,
    setup: impl FnOnce(&Script),
) -> Home {
    open_sized(cx, wide(), games, setup)
}

/// A computer game left unfinished, saved as the computer's page saves it.
fn unfinished(moves: &[&str]) -> SessionDocument {
    let host = kchess_domain::games::Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let saved =
        serde_json::from_value(json!({ "moves": moves, "level": "club", "color": "white" }))
            .expect("a saved game");
    let game =
        kchess_domain::games::computer::ComputerGame::resume(Some(saved), &host).expect("a game");
    SessionDocument::Computer(game.session(0.))
}

/// The page's actions, as Quick Pick lists them.
fn actions(home: &mut Home) -> Vec<Action> {
    home.read_with(|page, cx| page.actions(cx))
}

/// Where the unfinished game stands, as its card says.
fn state(home: &mut Home) -> Vec<String> {
    home.read(|page| {
        page.continue_game
            .as_ref()
            .map(|(game, _)| game.state.clone())
            .unwrap_or_default()
    })
}

/// The activity card says its account has no synced games.
fn shows_empty(home: &mut Home) -> bool {
    let activity = home.read(|page| page.activity()).expect("an activity");
    home.read_with(|_, cx| activity.read(cx).shows_empty())
}

/// Run `action` as Quick Pick does.
fn act(home: &mut Home, action: Action) {
    let page = home.page.clone();
    home.in_window(move |window, cx| {
        <HomePage as kchess_ui_nav::page::PageView>::act(&page, action, window, cx)
    });
}

// The page with nothing played, kept or due.

// The games played here.

// The game left unfinished.

// Today's practice.

/// Due long ago.
fn due_card() -> kchess_domain::training::repetition::Card {
    kchess_domain::training::repetition::Card {
        interval: 0.,
        ease: 2.5,
        due: 1.,
        reps: 0,
        lapses: 1,
    }
}

fn puzzle(id: &str) -> kchess_domain::training::puzzle::Puzzle {
    serde_json::from_value(json!({
        "id": id, "fen": START, "solution": ["e2e4"], "rating": 1500, "themes": [],
    }))
    .expect("a puzzle")
}

/// A study whose White repertoire has a line due, and a mistake due.
fn due_library() -> Library {
    let studies = serde_json::from_value(json!([{
        "id": "s1", "name": "1. e4", "pgn": "1. e4 e5 2. Nf3 *", "updatedAt": 1,
        "chapters": [{ "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3 *" }],
    }]))
    .expect("a study");
    let mistakes = serde_json::from_value(json!([
        { "id": "due", "fen": "8/8/8/8/8/8/1k6/R3K3 w - - 0 1", "solution": ["a1a8"],
          "judgment": "mistake", "dueAt": 1.0, "streak": 0, "attempts": 1 },
    ]))
    .expect("the mistakes");
    let card = serde_json::to_value(due_card()).expect("a card");
    let repertoire_schedule = serde_json::from_value(json!({
        "s1:white": { "e2e4 e7e5 g1f3": card },
    }))
    .expect("a schedule");
    Library {
        studies,
        mistakes,
        repertoire_schedule,
        ..Default::default()
    }
}

// Lichess.

// What Home works out.

