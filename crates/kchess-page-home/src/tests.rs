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

/// Before the first game, the board's card starts one: Play the computer, on the board too; there
/// is nothing to review, no recent games, nothing due, and one line to connect Lichess.
#[gpui_kit::test]
fn with_nothing_played_home_starts_a_game(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |_| {});
    assert!(home.shows("home-play"));
    assert!(!home.shows("home-continue"));
    assert!(!home.shows("home-review"));
    assert!(!home.shows("home-view-all"), "no recent games to list");
    assert!(!home.shows("home-due-mistakes"), "nothing due");
    assert!(home.read(|page| page.today.is_empty()));
    assert!(home.shows("home-connect"));
    assert_eq!(
        home.label("home-board").as_deref(),
        Some("Play the computer")
    );
    assert_eq!(
        home.read_with(|page, cx| page.board_fen(cx)).as_deref(),
        Some(START)
    );
    assert!(actions(&mut home).is_empty());
    act(&mut home, Action::Review);
    assert!(home.opened().is_empty(), "nothing to review");

    home.click("home-play");
    home.click("home-board");
    assert_eq!(home.opened(), ["Computer", "Computer"]);
}

/// Each place to start opens its page.
#[gpui_kit::test]
fn each_tile_opens_its_page(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |_| {});
    for tile in ["home-puzzles", "home-analysis", "home-local", "home-online"] {
        home.click(tile);
    }
    assert_eq!(home.opened(), ["Puzzles", "Analysis", "Local", "Online"]);
    assert_eq!(
        home.label("home-analysis").as_deref(),
        Some("Analysis board")
    );
}

/// Shown again, Home reads the unfinished game, what is due and the accounts again.
#[gpui_kit::test]
fn shown_again_home_reads_again(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |_| {});
    let before = (
        home.script.count::<calls::Session>(),
        home.script.count::<calls::PracticeLibrary>(),
        home.script.count::<calls::LoadData>(),
    );
    home.show();
    assert_eq!(home.script.count::<calls::Session>(), before.0 + 1);
    assert_eq!(home.script.count::<calls::PracticeLibrary>(), before.1 + 1);
    assert_eq!(home.script.count::<calls::LoadData>(), before.2 + 1);
}

// The games played here.

/// The last game is on the board, seen from your side, with who it was against and how it went:
/// the board and Review open it in Game history; the recent games list the newest without the
/// chess clock's, each opening its game, and View all opens Game history.
#[gpui_kit::test]
fn the_last_game_and_the_recent_ones_open_in_history(cx: &mut gpui_kit::TestAppContext) {
    let games = vec![
        game("old", "board", "standard", 1),
        game("clock", "clock", "standard", 9),
        against_the_computer("last", 5),
    ];
    let mut home = open(cx, games, |_| {});
    assert!(home.shows("home-review"));
    assert!(home.shows("home-play"), "a new game, not one to continue");
    assert_eq!(home.label("home-board").as_deref(), Some("Stockfish"));
    let fen = home
        .read_with(|page, cx| page.board_fen(cx))
        .expect("a board");
    assert!(fen.starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/"), "{fen}");
    assert_eq!(
        home.read_with(|page, cx| page
            .board
            .as_ref()
            .map(|(_, board)| { board.read(cx).state().orientation })),
        Some(shakmaty::Color::Black),
        "seen from your side"
    );

    assert_eq!(
        home.label(("home-game", 0usize)).as_deref(),
        Some("Stockfish vs You")
    );
    assert_eq!(
        home.label(("home-game", 1usize)).as_deref(),
        Some("Ann vs Bo")
    );
    assert!(
        !home.shows(("home-game", 2usize)),
        "the clock's session is no game"
    );

    home.click("home-board");
    home.click("home-review");
    home.click(("home-game", 1usize));
    home.click("home-view-all");
    assert_eq!(
        home.opened(),
        [
            r#"History:PlayedGame("last")"#,
            r#"History:PlayedGame("last")"#,
            r#"History:PlayedGame("old")"#,
            "History",
        ]
    );
    assert_eq!(actions(&mut home), [Action::Review]);
    assert_eq!(Action::Review.info().label, "Review last game");
}

/// A variant game is named by its variant beside the board and in its row; a standard one by
/// its opening, while opening names are shown.
#[gpui_kit::test]
fn the_last_game_is_named_by_its_variant_or_its_opening(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, vec![game("atomic", "board", "atomic", 2)], |_| {});
    assert_eq!(home.label("home-opening").as_deref(), Some("Atomic"));
    assert_eq!(
        home.label(("home-game", 0usize)).as_deref(),
        Some("Ann vs Bo, Atomic")
    );

    let mut home = open(cx, vec![game("e4", "board", "standard", 2)], |_| {});
    let opening = home.label("home-opening").expect("the opening");
    assert!(opening.contains("King's Knight Opening"), "{opening}");
    home.in_window(|_, cx| {
        kchess_ui_app::settings::change(cx, |settings| settings.frontend.show_opening_name = false)
    });
    assert!(
        !home.shows("home-opening"),
        "not while opening names are hidden"
    );
}

/// A game saved elsewhere on the app comes to the board's card and the recent games at once.
#[gpui_kit::test]
fn a_game_saved_comes_to_the_board_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        script.answer::<calls::SaveArchivedGame>(());
    });
    assert!(!home.shows("home-review"));
    home.in_window(|_, cx| {
        let played = cx.global::<kchess_ui_app::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            played.save(against_the_computer("new", 3), cx)
        });
    });
    assert!(home.shows("home-review"));
    assert_eq!(
        home.label(("home-game", 0usize)).as_deref(),
        Some("Stockfish vs You")
    );
    let fen = home
        .read_with(|page, cx| page.board_fen(cx))
        .expect("a board");
    assert!(fen.starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/"), "{fen}");
}

// The game left unfinished.

/// A computer game left unfinished is the board's: its position, its opponent and where it
/// stands, and Continue; nothing to review while it is, though a game was played.
#[gpui_kit::test]
fn an_unfinished_game_is_continued(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, vec![game("old", "board", "standard", 1)], |script| {
        script.answer::<calls::Session>(Some(unfinished(&["e2e4", "e7e5"])));
    });
    assert!(home.shows("home-continue"));
    assert!(!home.shows("home-play"));
    assert!(
        !home.shows("home-review"),
        "nothing to review while a game is left"
    );
    assert_eq!(
        home.read_with(|page, cx| page.board_fen(cx)).as_deref(),
        Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
    );
    let board = home.label("home-board").expect("the board's name");
    assert!(board.starts_with("Stockfish · "), "{board}");
    assert_eq!(state(&mut home), ["Move 2", "You play White", "Your move"]);
    assert!(actions(&mut home).is_empty());
    act(&mut home, Action::Review);

    home.click("home-continue");
    home.click("home-board");
    assert_eq!(home.opened(), ["Computer", "Computer"]);
}

/// The game ended in another window: Home offers the last game again. A failed read of it is
/// not the game being over: the card stays as it was.
#[gpui_kit::test]
fn an_unfinished_game_follows_the_profile(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, vec![game("old", "board", "standard", 1)], |script| {
        script.answer::<calls::Session>(Some(unfinished(&["e2e4"])));
    });
    assert!(home.shows("home-continue"));

    home.script.fail::<calls::Session>("the library is locked");
    let script = home.script.clone();
    home.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Sessions]));
    assert!(home.shows("home-continue"), "a failed read leaves the game");

    home.script.answer::<calls::Session>(None);
    let script = home.script.clone();
    home.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Sessions]));
    assert!(home.shows("home-play"));
    assert!(home.shows("home-review"));
    assert_eq!(actions(&mut home), [Action::Review]);
}

/// A game saved before either side moved, or one already over, is nothing to continue.
#[gpui_kit::test]
fn a_game_not_begun_is_nothing_to_continue(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        script.answer::<calls::Session>(Some(unfinished(&[])));
    });
    assert!(home.shows("home-play"));
    assert!(!home.shows("home-continue"));
}

/// In a narrow window the smaller board stands beside what it shows, each fact on its own line,
/// and the places to start one under another.
#[gpui_kit::test]
fn a_narrow_window_stacks_the_card(cx: &mut gpui_kit::TestAppContext) {
    let narrow = gpui_kit::size(px(420.), px(900.));
    let mut home = open_sized(
        cx,
        narrow,
        vec![game("old", "board", "standard", 1)],
        |script| {
            script.answer::<calls::Session>(Some(unfinished(&["e2e4", "e7e5"])));
        },
    );
    assert!(home.shows("home-continue"));
    assert_eq!(state(&mut home), ["Move 2", "You play White", "Your move"]);
    let (board, tile) = home.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        (
            window.find("home-board").bounds().size.width,
            window.find("home-puzzles").bounds(),
        )
    });
    assert_eq!(board, px(200.), "the smaller board");
    assert!(tile.size.width >= TILE, "a tile never narrower than a tile");

    let mut home = open_sized(
        cx,
        narrow,
        vec![game("old", "board", "standard", 1)],
        |_| {},
    );
    assert!(home.shows("home-review"));
    assert!(home.shows("home-play"));
}

// Today's practice.

/// Practice due: a repertoire's lines, your mistakes, the endgames and the puzzles missed, each
/// counted and each opening its practice.
#[gpui_kit::test]
fn todays_practice_opens_what_is_due(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        script
            .answer::<calls::PracticeLibrary>(due_library())
            .answer::<calls::RunSchedule>(vec![RunCard {
                variant: "kr-vs-k".into(),
                card: due_card(),
            }])
            .answer::<calls::PuzzleSchedule>(vec![PuzzleCard {
                puzzle: puzzle("p1"),
                card: due_card(),
            }]);
    });
    assert_eq!(
        home.label(("home-due-repertoire", 0usize)).as_deref(),
        Some("1. e4 · White: 1 line")
    );
    assert_eq!(
        home.label("home-due-mistakes").as_deref(),
        Some("Your mistakes: 1 position")
    );
    assert_eq!(
        home.label("home-due-endgames").as_deref(),
        Some("Missed endgames: 1 endgame")
    );
    assert_eq!(
        home.label("home-due-puzzles").as_deref(),
        Some("Missed puzzles: 1 puzzle")
    );
    for row in [
        gpui_kit::ElementId::from(("home-due-repertoire", 0usize)),
        "home-due-mistakes".into(),
        "home-due-endgames".into(),
        "home-due-puzzles".into(),
    ] {
        home.click(row);
    }
    let opened = home.opened();
    assert_eq!(
        opened[..3],
        [
            r#"Practice:ReviewStudy { study: "s1", color: White }"#,
            "Practice:Mistakes",
            "Practice:MissedEndgames",
        ]
    );
    assert!(
        opened[3].starts_with("Puzzles:ReviewPuzzles(["),
        "{}",
        opened[3]
    );
    assert!(opened[3].contains(r#"id: "p1""#), "{}", opened[3]);
}

/// A read of what is due that fails shows nothing due rather than a part of it.
#[gpui_kit::test]
fn a_failed_read_of_what_is_due_shows_none(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        script
            .answer::<calls::PracticeLibrary>(due_library())
            .fail::<calls::PuzzleSchedule>("the puzzles are locked");
    });
    assert!(!home.shows("home-due-mistakes"));
    assert!(home.read(|page| page.today.is_empty()));
}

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

/// With no account, Connect Lichess signs in through the browser: the account then shows its
/// activity in place of the line to connect.
#[gpui_kit::test]
fn connecting_lichess_shows_the_accounts_activity(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        lichess_activity(script, Vec::new());
        script
            .answer::<calls::ConnectLichess>(ConnectedLichess {
                data: app_data(&[("alice", true)]),
                username: "alice".into(),
            })
            .answer::<calls::SyncGames>(app_data(&[("alice", true)]))
            .answer::<calls::AccountEmail>(kchess_contracts::types::Reply::Done(String::new()))
            .answer::<calls::AccountKid>(kchess_contracts::types::Reply::Done(false));
    });
    assert!(home.read(|page| page.activity().is_none()));
    // The core keeps the account from now on.
    home.script
        .answer::<calls::LoadData>(app_data(&[("alice", true)]));
    home.click("home-connect");
    assert_eq!(home.script.count::<calls::ConnectLichess>(), 1);
    assert!(!home.shows("home-connect"));
    let activity = home.read(|page| page.activity()).expect("alice's activity");
    let summary = home.read_with(|_, cx| activity.read(cx).summary());
    assert_eq!(summary, ("Lichess", "@alice".to_string(), 1200.));
    let synced = home.script.calls::<calls::SyncGames>();
    assert_eq!(synced, [vec![json!("alice")]], "a new account is synced");
}

/// The account signed in shows the profile saved last time at once, then Lichess's: its record,
/// a card for each speed played most, and a press on one shows that speed's chart.
#[gpui_kit::test]
fn the_accounts_ratings_show_saved_then_current(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
    });
    let fresh = home.script.hold::<calls::Profile>();
    home.show();
    assert_eq!(
        home.label("home-perf-blitz").as_deref(),
        Some("Blitz rating 1500"),
        "what was saved last time, at once"
    );
    fresh.release();
    assert_eq!(
        home.label("home-perf-blitz").as_deref(),
        Some("Blitz rating 1510")
    );
    assert!(home.shows("home-record"));
    assert!(home.shows("home-perf-puzzle"));
    assert!(
        !home.shows("home-perf-bullet"),
        "a speed never played has no card"
    );
    let asked = home.script.calls::<calls::Profile>();
    assert_eq!(asked.last(), Some(&vec![json!("alice")]));

    assert_eq!(home.selected("home-perf-rapid"), Some(false));
    home.click("home-perf-rapid");
    assert_eq!(home.selected("home-perf-rapid"), Some(true));
    assert_eq!(home.selected("home-perf-blitz"), Some(false));
}

/// Lichess not answering leaves the profile saved last time.
#[gpui_kit::test]
fn lichess_failing_leaves_the_saved_profile(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.fail::<calls::Profile>("Lichess is down");
    });
    assert_eq!(
        home.label("home-perf-blitz").as_deref(),
        Some("Blitz rating 1500")
    );
}

/// Lichess answered the profile but not its rating history: the ratings it answered show all the
/// same. Both were dropped for the one that failed, and the ratings saved last time stayed.
#[gpui_kit::test]
fn a_profile_answered_shows_though_its_history_failed(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.fail::<calls::RatingHistory>("Lichess is down");
    });
    assert_eq!(
        home.label("home-perf-blitz").as_deref(),
        Some("Blitz rating 1510")
    );
}

/// The account's synced games are listed, each opening in Game history, and View all opens its
/// Lichess games there; Sync games downloads the account's new games, and the list is read again
/// once the sync ends.
#[gpui_kit::test]
fn the_accounts_games_open_and_sync(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(
            script,
            vec![
                lichess_game("g1", "alice", "bob"),
                lichess_game("g2", "alice", "carol"),
            ],
        );
        script.answer::<calls::SyncGames>(app_data(&[("alice", true)]));
    });
    assert_eq!(
        home.label(("home-lichess-game", 1usize)).as_deref(),
        Some("Game against carol")
    );
    assert!(
        !home.shows("home-lichess-sync"),
        "games to show, no empty state"
    );
    let asked = home.script.calls::<calls::GamePage>();
    let query = &asked.last().expect("the games read")[0];
    assert_eq!(query["account"], "alice");
    assert_eq!(query["limit"], 6);

    home.click(("home-lichess-game", 0usize));
    home.click("home-lichess-all");
    let opened = home.opened();
    assert!(
        opened[0].starts_with("History:LichessGame("),
        "{}",
        opened[0]
    );
    assert!(opened[0].contains(r#"id: "g1""#), "{}", opened[0]);
    assert_eq!(opened[1], "History:LichessGames");

    let read = home.script.count::<calls::GamePage>();
    home.click("home-sync");
    assert_eq!(
        home.script.calls::<calls::SyncGames>(),
        [vec![json!("alice")]]
    );
    assert!(
        home.script.count::<calls::GamePage>() > read,
        "the games are read again once the sync ends"
    );
}

/// No synced games yet: the account's card says so once it has read them, with Sync games.
#[gpui_kit::test]
fn no_synced_games_offers_a_sync(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.answer::<calls::SyncGames>(app_data(&[("alice", true)]));
    });
    assert!(shows_empty(&mut home));
    assert!(home.shows("home-lichess-sync"));
    assert!(!home.shows("home-lichess-all"), "nothing to view");
    home.click("home-lichess-sync");
    assert_eq!(
        home.script.calls::<calls::SyncGames>(),
        [vec![json!("alice")]]
    );
}

/// Off the network, neither Sync games can be pressed.
#[gpui_kit::test]
fn offline_the_games_cannot_be_synced(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.answer::<calls::SyncGames>(app_data(&[("alice", true)]));
    });
    assert!(home.enabled("home-sync"));
    home.in_window(|_, cx| {
        use gpui_kit::AppContext as _;
        let network = cx.new(|_| kchess_ui_app::network::Network {
            online: false,
            pinned: true,
        });
        cx.set_global(kchess_ui_app::network::NetworkHandle(network));
        cx.refresh_windows();
    });
    assert_eq!(home.disabled("home-sync"), Some(true));
    assert_eq!(home.disabled("home-lichess-sync"), Some(true));
    home.click("home-sync");
    home.click("home-lichess-sync");
    assert_eq!(home.script.count::<calls::SyncGames>(), 0);
}

/// The activity follows the account chosen to play online.
#[gpui_kit::test]
fn the_activity_follows_the_account_chosen_to_play(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        script
            .answer::<calls::LoadData>(app_data(&[("alice", true), ("bob", true)]))
            .answer::<calls::AccountEmail>(kchess_contracts::types::Reply::Done(String::new()))
            .answer::<calls::AccountKid>(kchess_contracts::types::Reply::Done(false));
        lichess_activity(script, Vec::new());
    });
    let shown = |home: &mut Home| {
        let activity = home.read(|page| page.activity()).expect("an activity");
        home.read_with(|_, cx| activity.read(cx).summary().1)
    };
    assert_eq!(shown(&mut home), "@alice");
    home.in_window(|_, cx| kchess_ui_app::accounts::set_active_account("bob", cx));
    assert_eq!(shown(&mut home), "@bob");
    let asked = home.script.calls::<calls::GamePage>();
    assert_eq!(asked.last().expect("bob's games")[0]["account"], "bob");
}

/// A read of the games that fails shows why in their place, with no empty state; a later read
/// that succeeds shows the games.
#[gpui_kit::test]
fn a_failed_read_of_the_games_shows_why(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.fail::<calls::GamePage>("The games could not be read.");
    });
    assert!(home.shows("home-lichess-error"));
    assert!(!shows_empty(&mut home));
    assert!(
        !home.shows("home-lichess-sync"),
        "no sync offered for a read that failed"
    );

    home.script.answer::<calls::GamePage>(GamePage {
        games: vec![lichess_game("g1", "alice", "bob")],
        total: 1,
    });
    home.show();
    assert!(!home.shows("home-lichess-error"));
    assert!(home.shows(("home-lichess-game", 0usize)));
}

/// A Chess.com player's card, with no Lichess account: built from the synced games, its sync is
/// Chess.com's and View all opens the player's games; Lichess is never asked.
#[gpui_kit::test]
fn a_chesscom_players_activity(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        let player = vec![ChesscomAccount {
            username: "Hikaru".into(),
            added_at: 0,
            last_synced_at: None,
        }];
        lichess_activity(
            script,
            vec![lichess_game("c1", "hikaru@chess.com", "magnus")],
        );
        let history = serde_json::from_value(json!([
            { "name": "rapid", "points": [[2024, 0, 1, 2700], [2024, 0, 2, 2750]] },
        ]))
        .expect("a history");
        let report = kchess_contracts::types::InsightsReport {
            by_speed: vec![kchess_contracts::types::SpeedRecord {
                speed: "rapid".into(),
                record: kchess_contracts::types::GameRecord {
                    total: 3,
                    ..Default::default()
                },
            }],
            ..Default::default()
        };
        script
            .answer::<calls::ChesscomAccounts>(player.clone())
            .answer::<calls::GameRatingHistory>(history)
            .answer::<calls::Insights>(report)
            .answer::<calls::SyncChesscomGames>(player);
    });
    let activity = home
        .read(|page| page.activity())
        .expect("the player's activity");
    let summary = home.read_with(|_, cx| activity.read(cx).summary());
    assert_eq!(summary.0, "Chess.com");
    assert_eq!(summary.1, "@Hikaru");
    assert!(!home.shows("home-connect"));
    assert_eq!(
        home.label("home-perf-rapid").as_deref(),
        Some("Rapid rating 2750")
    );
    assert!(!home.shows("home-perf-blitz"), "only the speed played");
    assert_eq!(home.script.count::<calls::Profile>(), 0);
    assert_eq!(home.script.count::<calls::CachedProfile>(), 0);

    home.click("home-lichess-all");
    assert_eq!(
        home.opened(),
        [format!(
            "History:LichessAccount({:?})",
            kchess_domain::chesscom::account_of("Hikaru")
        )]
    );
    let sync = home.script.hold::<calls::SyncChesscomGames>();
    home.click("home-sync");
    assert_eq!(
        home.script.calls::<calls::SyncChesscomGames>(),
        [vec![json!("Hikaru")]]
    );
    assert_eq!(home.disabled("home-sync"), Some(true), "while it syncs");
    sync.release();
    home.settle();
    assert!(home.enabled("home-sync"));
}

/// Signed out, the account's activity goes and the line to connect comes back.
#[gpui_kit::test]
fn signed_out_the_activity_goes(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
    });
    assert!(home.shows("home-perf-blitz"));
    home.script.answer::<calls::LoadData>(app_data(&[]));
    let script = home.script.clone();
    home.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    assert!(!home.shows("home-perf-blitz"));
    assert!(home.shows("home-connect"));
}

/// In a window under 900px wide, the chart and the games stack.
#[gpui_kit::test]
fn a_narrow_window_stacks_the_chart_and_the_games(cx: &mut gpui_kit::TestAppContext) {
    let narrow = gpui_kit::size(px(800.), px(1400.));
    let mut home = open_sized(cx, narrow, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, vec![lichess_game("g1", "alice", "bob")]);
    });
    home.wait(Duration::from_millis(100));
    let (chart, game) = home.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        (
            window.find("rating-history-area").bounds(),
            window.find(("home-lichess-game", 0usize)).bounds(),
        )
    });
    assert!(game.origin.y >= chart.bottom(), "{chart:?} {game:?}");
}

// What Home works out.

#[test]
fn recent_games_are_the_newest_without_clock_sessions() {
    let games = [
        game("old", "computer", "standard", 1),
        game("clock", "clock", "standard", 9),
        game("new", "board", "standard", 5),
        game("mid", "computer", "standard", 3),
    ];
    let ids =
        |shown: Vec<PlayedGame>| -> Vec<String> { shown.into_iter().map(|game| game.id).collect() };
    assert_eq!(ids(newest(&games, 6)), ["new", "mid", "old"]);
    assert_eq!(ids(newest(&games, 2)), ["new", "mid"]);
    assert!(newest(&[], 6).is_empty());
}

#[test]
fn a_recent_game_names_its_variant_only_when_it_has_one() {
    let standard = game("g", "board", "standard", 1);
    assert_eq!(game_label(&standard), "Ann vs Bo");
    assert_eq!(game_detail(&standard), "2 moves");
    let atomic = game("g", "board", "atomic", 1);
    assert_eq!(game_label(&atomic), "Ann vs Bo, Atomic");
    assert_eq!(game_detail(&atomic), "Atomic · 2 moves");
}

/// Review opens the last game played in History.
#[gpui_kit::test]
fn review_opens_the_last_game_in_history(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let game = serde_json::from_value(json!({
        "id": "g", "source": "computer", "white": "You", "black": "Stockfish",
        "result": "1-0", "finished": true, "reason": "-", "startedAt": 1, "updatedAt": 2,
        "timeControl": "-", "moves": ["e2e4", "e7e5"],
        "setup": { "variant": "standard", "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" },
    }))
    .expect("a played game");
    let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
    let shell = app.with_window(|window, cx| {
        let library = kchess_contracts::types::Library {
            games: vec![game],
            ..Default::default()
        };
        crate::played::init(&library, cx);
        let page = cx.new(|cx| super::HomePage::new(window, cx));
        let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        page.update(cx, |page, cx| page.act(super::Action::Review, window, cx));
        shell
    });
    assert_eq!(*shell.opened.borrow(), [r#"History:PlayedGame("g")"#]);
}

/// The activity is the account chosen to play online's, else the first Chess.com player's.
#[test]
fn the_activity_shown_is_the_chosen_accounts_else_a_chesscom_players() {
    let player = |name: &str| kchess_contracts::types::ChesscomAccount {
        username: name.into(),
        added_at: 0,
        last_synced_at: None,
    };
    let players = [player("Hikaru"), player("Magnus")];
    assert_eq!(
        super::shown_account(Some("alice".into()), &players),
        Some("alice".into())
    );
    assert_eq!(
        super::shown_account(None, &players),
        Some(kchess_domain::chesscom::account_of("Hikaru"))
    );
    assert_eq!(super::shown_account(None, &[]), None);
}

/// The activity follows the account: another account loads in the same card, the same one
/// keeps it, and none takes it away.
#[gpui_kit::test]
fn the_activity_follows_the_account_shown(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
    let page = app.with_window(|window, cx| {
        crate::played::init(&Default::default(), cx);
        cx.new(|cx| super::HomePage::new(window, cx))
    });
    let shown = |app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|_, cx| {
            let page = page.read(cx);
            page.activity
                .as_ref()
                .map(|(account, view)| (account.clone(), view.entity_id()))
        })
    };
    let follow = |account: Option<&str>, app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                page.follow_activity(account.map(str::to_string), window, cx)
            })
        })
    };
    assert_eq!(shown(&mut app), None, "no account, no activity");
    follow(Some("alice"), &mut app);
    let (account, card) = shown(&mut app).expect("alice's activity");
    assert_eq!(account, "alice");
    follow(Some("alice"), &mut app);
    assert_eq!(shown(&mut app), Some(("alice".into(), card)));
    follow(Some("bob"), &mut app);
    assert_eq!(shown(&mut app), Some(("bob".into(), card)), "the same card");
    follow(None, &mut app);
    assert_eq!(shown(&mut app), None);
}

/// A 1000px window with the sidebar open leaves Home about 680px: the tiles once shared
/// what was left beside the board and were cut short ("Analysis bo…").
#[test]
fn tiles_are_never_narrower_than_a_tile() {
    assert_eq!(arrangement(px(683.)), (true, 2));
    assert_eq!(arrangement(px(1280.)), (false, 2));
    assert_eq!(arrangement(px(380.)), (true, 1));
    assert_eq!(arrangement(px(769.)), (true, 2));
    for width in (300..1400).step_by(7) {
        let (stacked, per_row) = arrangement(px(width as f32));
        let beside = if stacked { 0. } else { 334. + 24. };
        let room = width as f32 - beside - 12. * (per_row as f32 - 1.);
        assert!(
            per_row == 1 || room / per_row as f32 >= TILE.as_f32(),
            "{width}px fits {per_row} tiles"
        );
    }
}

/// The unfinished game's card counts from where it started: a Crazyhouse game from the
/// analysis board with Black to move at move 4, and the usual start.
#[test]
fn an_unfinished_game_says_whose_move_from_its_own_start() {
    let card = |saved: serde_json::Value| {
        let host = kchess_domain::games::Host {
            now: 0.,
            allowed: true,
            ready: false,
        };
        let saved = serde_json::from_value(saved).expect("a saved game");
        let game = kchess_domain::games::computer::ComputerGame::resume(Some(saved), &host)
            .expect("a game");
        super::continue_line(&game.session(0.))
            .expect("an unfinished game")
            .state
    };
    let from_position = json!({
        "version": 2,
        "setup": {
            "variant": "crazyhouse",
            "fen": "rnb1kbnr/ppp1pppp/8/3q4/8/4P3/PPPP1PPP/RNBQKBNR/P b KQkq - 0 3",
        },
        "moves": ["d5e5"],
        "level": "club",
        "color": "black",
    });
    assert_eq!(
        card(from_position),
        [
            "Crazyhouse",
            "Move 4",
            "You play Black",
            "Stockfish to move"
        ]
    );
    let usual = json!({
        "moves": ["e2e4", "e7e5", "g1f3"],
        "level": "club",
        "color": "black",
    });
    assert_eq!(card(usual), ["Move 2", "You play Black", "Your move"]);
}

/// A game the computer and you have not begun, or one that is over, is nothing to continue.
#[test]
fn only_a_game_begun_and_not_over_is_offered_to_continue() {
    let host = kchess_domain::games::Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let line = |saved: serde_json::Value| {
        let saved = serde_json::from_value(saved).expect("a saved game");
        let game = kchess_domain::games::computer::ComputerGame::resume(Some(saved), &host)
            .expect("a game");
        super::continue_line(&game.session(0.)).map(|line| (line.opponent, line.state))
    };
    assert!(line(json!({ "moves": [], "level": "club", "color": "white" })).is_none());
    let fools_mate = ["f2f3", "e7e5", "g2g4", "d8h4"];
    assert!(line(json!({ "moves": fools_mate, "level": "club", "color": "white" })).is_none());
    let (opponent, state) =
        line(json!({ "moves": ["e2e4"], "level": "max", "color": "white" })).expect("a game");
    assert_eq!(opponent.1.as_deref(), Some("Full strength"));
    assert!(opponent.0.starts_with("Stockfish · "), "{opponent:?}");
    assert_eq!(state, ["Move 1", "You play White", "Stockfish to move"]);
}
