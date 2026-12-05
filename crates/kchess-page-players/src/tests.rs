//! The Players page over a scripted core, in a shell holding only it: the leaderboards and their
//! title filter, a Lichess player looked up with their record, games, tournaments and notes, the
//! buttons that follow, message, block, challenge and watch them, a Chess.com player and a FIDE
//! card, and the answers that fail or come out of order.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, Focusable as _, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, CachedProfile, ChesscomPlayer, Crosstable, FidePlayer, FideRatingHistory,
    FideRatingPoint, LeaderboardEntry, LichessRelation, LichessUser, MessageSent, PerfStats,
    PerfType, PlayedTournament, PlayerNote, PresenceReport, RatingSeries, Reply, TopList,
    TournamentSystem, UserPresence, ViewPreference,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use kchess_ui_nav::testing::OnlyPage;
use serde_json::json;

use super::{ALL_CATEGORIES, Action, PlayersPage, hours, played_perfs, title_choices, title_shown};
use kchess_ui_board::game::is_username;

/// The account signed in, connected to Lichess.
const ACCOUNT: &str = "alice";
/// The player looked up, who is playing now.
const RIVAL: &str = "Rival";
/// The arena Rival played.
const ARENA: &str = "arena1";
/// A FIDE player's id.
const FIDE_ID: u64 = 46_616_543;

fn entry(username: &str, title: Option<&str>, rating: f64) -> LeaderboardEntry {
    LeaderboardEntry {
        username: username.into(),
        title: title.map(str::to_string),
        rating,
        progress: 0.,
        online: None,
    }
}

/// Blitz's leaderboard: two GMs with an untitled player and an IM between them.
fn board() -> Vec<LeaderboardEntry> {
    vec![
        entry("GrandA", Some("GM"), 3100.),
        entry("Plain", None, 3000.),
        entry("Intl", Some("IM"), 2950.),
        entry("GrandB", Some("GM"), 2900.),
    ]
}

/// Bullet's and blitz's top ten, ten players each.
fn tops() -> Vec<TopList> {
    let ten = |name: &str, best: f64| {
        (0..10)
            .map(|place| entry(&format!("{name}{place}"), None, best - f64::from(place)))
            .collect()
    };
    vec![
        TopList {
            perf: PerfType::Bullet,
            players: ten("BulletKing", 3200.),
        },
        TopList {
            perf: PerfType::Blitz,
            players: ten("BlitzQueen", 3050.),
        },
    ]
}

/// A Lichess player's profile: 1900 in blitz over ten games, three games in all.
fn profile(username: &str) -> LichessUser {
    serde_json::from_value(json!({
        "username": username,
        "perfs": { "blitz": { "rating": 1900, "games": 10 } },
        "count": { "all": 3 },
    }))
    .expect("a profile")
}

fn perf_stats() -> PerfStats {
    serde_json::from_value(json!({
        "perf": "blitz",
        "rating": 1900.4,
        "rank": 1234,
        "count": { "all": 10, "rated": 10, "win": 6, "loss": 3, "draw": 1 },
        "bestWins": [],
        "worstLosses": [],
        "winStreak": { "current": 1, "best": 3 },
        "lossStreak": { "current": 0, "best": 2 },
    }))
    .expect("a perf record")
}

fn played() -> PlayedTournament {
    serde_json::from_value(json!({
        "tournament": {
            "id": ARENA, "system": "arena", "name": "Hourly Blitz Arena", "status": "finished",
            "variant": "standard", "variantName": "Standard", "rated": true,
            "clock": { "limit": 180, "increment": 0 }, "nbPlayers": 80, "startsAt": 0,
            "playable": true,
        },
        "rank": 3, "score": 21, "games": 9,
    }))
    .expect("a tournament played")
}

fn chesscom_player(username: &str) -> ChesscomPlayer {
    serde_json::from_value(json!({
        "username": username,
        "ratings": [
            { "speed": "blitz", "rating": 1400, "win": 2, "draw": 0, "loss": 1 },
            { "speed": "rapid", "rating": 1500, "win": 30, "draw": 5, "loss": 10 },
        ],
    }))
    .expect("a Chess.com player")
}

fn fide_player() -> FidePlayer {
    FidePlayer {
        id: FIDE_ID,
        name: "Erigaisi, Arjun".into(),
        title: Some("GM".into()),
        federation: "IND".into(),
        year: Some(2003),
        inactive: false,
        standard: Some(2782),
        rapid: Some(2700),
        blitz: Some(2766),
    }
}

/// The accounts the page reads: alice, connected to Lichess, in kid mode when `kid` says.
fn app_data() -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core,
        accounts: vec![Account {
            username: ACCOUNT.into(),
            connected: true,
            last_synced_at: None,
            synced_play_time: None,
            game_alerts: true,
        }],
        game_count: 0,
    }
}

/// What the page and the accounts read, answered: alice's accounts, the blitz leaderboard and
/// the top tens, Rival (playing now) with a blitz record, a score of 2½–1½ against alice, two
/// points of rating history, no games or activity, one arena played, no notes yet, Chess.com and
/// FIDE players, and each write taken.
fn script_core(script: &Script, kid: &Arc<AtomicBool>) {
    let kid = kid.clone();
    script
        .answer::<calls::LoadData>(app_data())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::SearchPlayers>(Vec::new())
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: None,
            rating_history: None,
            profile_fetched_at: None,
        })
        .answer::<calls::AccountEmail>(Reply::Done(String::new()))
        .answer::<calls::LoginChecks>(Vec::new())
        .on::<calls::AccountKid>(move |_| Ok(Reply::Done(kid.load(Ordering::SeqCst))))
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::Leaderboard>(board())
        .answer::<calls::TopPlayers>(tops())
        .on::<calls::Profile>(|call| Ok(profile(&call.username.0)))
        .on::<calls::Presence>(|call| {
            Ok(PresenceReport {
                users: call
                    .usernames
                    .0
                    .iter()
                    .map(|name| {
                        let presence = UserPresence {
                            online: true,
                            playing: true,
                            ..Default::default()
                        };
                        (name.to_lowercase(), presence)
                    })
                    .collect(),
                latency_ms: 40,
            })
        })
        .on::<calls::Crosstable>(|call| {
            Ok(Crosstable {
                users: [
                    (call.a.0.to_lowercase(), 2.5),
                    (call.b.0.to_lowercase(), 1.5),
                ]
                .into_iter()
                .collect(),
                nb_games: 4,
                matchup: None,
            })
        })
        .answer::<calls::Relation>(Reply::Done(LichessRelation {
            following: false,
            blocking: false,
        }))
        .answer::<calls::PlayerPerf>(perf_stats())
        .answer::<calls::RecentGames>(Vec::new())
        .answer::<calls::RatingHistory>(vec![RatingSeries {
            name: "Blitz".into(),
            points: vec![[2026, 0, 1, 1880], [2026, 0, 5, 1900]],
        }])
        .answer::<calls::Activity>(Vec::new())
        .answer::<calls::PlayedTournaments>(vec![played()])
        .answer::<calls::CreatedTournaments>(Vec::new())
        .answer::<calls::PlayerNotes>(Reply::Done(Vec::new()))
        .answer::<calls::AddPlayerNote>(Reply::Done(true))
        .answer::<calls::SendMessage>(Reply::Done(MessageSent { sent: true }))
        .answer::<calls::SetRelation>(Reply::Done(true))
        .answer::<calls::AddAccount>(app_data())
        .on::<calls::ChesscomPlayer>(|call| Ok(chesscom_player(&call.username.0)))
        .answer::<calls::FidePlayer>(fide_player())
        .answer::<calls::FideRatings>(FideRatingHistory {
            standard: vec![
                FideRatingPoint {
                    year: 2025,
                    month: 1,
                    rating: 2750,
                },
                FideRatingPoint {
                    year: 2025,
                    month: 6,
                    rating: 2782,
                },
            ],
            rapid: Vec::new(),
            blitz: Vec::new(),
        });
}

struct Players {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<PlayersPage>,
    shell: Rc<OnlyPage>,
}

/// The page in a window of its own, wide and tall enough to show every card, in a shell holding
/// only it, over a scripted core that answers as `script_core` does; `prepare` runs first, on
/// the script and the app (a call that fails, a preference kept).
fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    kid: bool,
    prepare: impl FnOnce(&Script, &mut gpui_kit::App),
) -> Players {
    let (mut app, script) = Started::scripted(cx);
    script_core(&script, &Arc::new(AtomicBool::new(kid)));
    app.with_window(|_, cx| {
        prepare(&script, cx);
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    // Kid mode is read with the connected logins' permissions.
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.check_logins(cx))
    });
    app.cx().run_until_parked();
    let (window, page) = app.with_window(|_, cx| {
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (window, page) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| PlayersPage::new(window, cx))
        })
        .expect("a window");
        let window = window
            .downcast::<gpui_kit::base::Root>()
            .expect("the window's root");
        (window, page)
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx().run_until_parked();
    Players {
        app,
        script,
        window,
        page,
        shell,
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Players {
    open_with(cx, false, |_, _| {})
}

impl Players {
    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    /// Work on the page in its window, then let what it started run.
    fn on_page<R>(
        &mut self,
        work: impl FnOnce(
            &mut PlayersPage,
            &mut gpui_kit::Window,
            &mut gpui_kit::Context<PlayersPage>,
        ) -> R,
    ) -> R {
        let page = self.page.clone();
        let done = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                page.update(cx, |page, cx| work(page, window, cx))
            })
            .expect("the window");
        self.app.cx().run_until_parked();
        done
    }

    fn read<R>(&mut self, read: impl FnOnce(&PlayersPage) -> R) -> R {
        self.page.read_with(self.app.cx(), |page, _| read(page))
    }

    fn actions(&mut self) -> Vec<Action> {
        let page = self.page.clone();
        self.app.with_window(|_, cx| page.read(cx).actions(cx))
    }

    /// Look `name` up on Lichess, as a profile link does.
    fn show(&mut self, name: &str) {
        self.on_page(|page, window, cx| page.show_player(name, window, cx));
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| {
            window
                .try_find(id)
                .and_then(|element| element.label().map(str::to_string))
        })
    }

    fn shows_label(&mut self, label: &str) -> bool {
        self.drawn(|window, _| window.try_find_by_label(label).is_some())
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    /// Press where the element named `label` is drawn, as a pointer would: a menu's item.
    fn click_label(&mut self, label: &str) {
        let at: Point<Pixels> = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.drawn(|window, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        });
        self.app.cx().run_until_parked();
    }

    /// Type `text` into the search field, as keys would, and let the search settle.
    fn type_text(&mut self, text: &str) {
        let input = self.read(|page| page.input.clone());
        self.drawn(|window, cx| {
            input.read(cx).focus_handle(cx).focus(window, cx);
            window.input(text, cx);
        });
        self.app
            .cx()
            .executor()
            .advance_clock(Duration::from_secs(1));
        self.app.cx().run_until_parked();
    }

    fn press(&mut self, key: &str) {
        self.drawn(|window, cx| window.press(key, cx));
        self.app.cx().run_until_parked();
    }

    /// Empty the search field, as keys would.
    fn clear_field(&mut self) {
        let input = self.read(|page| page.input.clone());
        self.drawn(|window, cx| {
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        self.press("secondary-a");
        self.press("backspace");
        self.app
            .cx()
            .executor()
            .advance_clock(Duration::from_secs(1));
        self.app.cx().run_until_parked();
    }

    fn typed(&mut self) -> String {
        let input = self.read(|page| page.input.clone());
        self.app
            .with_window(|_, cx| input.read(cx).value().to_string())
    }

    fn opened(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
    }
}

/// The leaderboard of the speed kept, while no player is open.
#[gpui_kit::test]
fn the_leaderboard_lists_the_speed_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let asked = players.script.calls::<calls::Leaderboard>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some("blitz"));
    for row in 0..4usize {
        assert!(players.shows(("players-board-row", row)), "row {row}");
    }
    assert!(players.actions().is_empty(), "no player is open");
}

/// A title kept from last time shows only that title's players; Show all players brings the rest
/// back when none hold it, every name starting at one place.
#[gpui_kit::test]
fn the_leaderboard_shows_one_title(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |_, cx| {
        kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardTitle(Some("GM".into())));
    });
    assert!(players.shows(("players-board-row", 0usize)));
    assert!(players.shows(("players-board-row", 3usize)));
    assert!(!players.shows(("players-board-row", 1usize)));
    assert!(!players.shows(("players-board-row", 2usize)));
    players.on_page(|page, _, cx| page.show_titles("WGM".into(), cx));
    assert!(!players.shows(("players-board-row", 0usize)));
    players.click("players-board-all");
    assert!(players.shows(("players-board-row", 1usize)));
    // Titles have their own column, so every name starts at one place.
    let starts = players.drawn(|window, _| {
        [0usize, 1, 2].map(|row| window.find(("players-board-player", row)).bounds().origin.x)
    });
    assert!(starts.iter().all(|x| *x == starts[0]), "{starts:?}");
    let kept = players
        .app
        .with_window(|_, cx| kchess_ui_app::prefs::get(cx).leaderboard_title.clone());
    assert_eq!(kept.as_deref(), Some("all"));
}

/// All categories shows every leaderboard's top ten; a category's name opens its whole
/// leaderboard.
#[gpui_kit::test]
fn all_categories_lists_every_top_ten(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.on_page(|page, window, cx| page.show_category(ALL_CATEGORIES.into(), window, cx));
    assert_eq!(players.script.count::<calls::TopPlayers>(), 1);
    assert_eq!(
        players.label(("players-tops-category", 0usize)).as_deref(),
        Some("Bullet")
    );
    assert_eq!(
        players.label(("players-tops-row", 0usize)).as_deref(),
        Some("1. BulletKing0, 3200")
    );
    // Blitz's list follows Bullet's ten places.
    assert_eq!(
        players.label(("players-tops-row", 10usize)).as_deref(),
        Some("1. BlitzQueen0, 3050")
    );
    players.click(("players-tops-category", 0usize));
    assert!(!players.shows("players-tops"));
    let asked = players.script.calls::<calls::Leaderboard>();
    assert_eq!(
        asked.last().expect("a leaderboard")[0].as_str(),
        Some("bullet")
    );
    assert!(players.shows(("players-board-row", 0usize)));
}

/// A leaderboard Lichess does not send says so, with Try again, which reads it again.
#[gpui_kit::test]
fn a_failed_leaderboard_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::Leaderboard>("Lichess is down for maintenance.");
    });
    assert!(players.shows("players-board-retry"));
    assert!(!players.shows(("players-board-row", 0usize)));
    players.script.answer::<calls::Leaderboard>(board());
    players.click("players-board-retry");
    assert!(players.shows(("players-board-row", 0usize)));
}

/// A player looked up shows their profile, presence, record in their most played speed, your
/// score against them, rating history and tournaments; each of their buttons is offered.
#[gpui_kit::test]
fn a_player_looked_up_shows_their_profile_and_record(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    assert_eq!(players.typed(), RIVAL);
    assert!(!players.shows("players-board"), "the leaderboard gives way");
    assert_eq!(players.label("players-rating").as_deref(), Some("1900"));
    let perf = players.script.calls::<calls::PlayerPerf>();
    assert_eq!(perf[0][1].as_str(), Some("blitz"));
    assert!(players.read(|page| page.status.as_ref().is_some_and(|status| status.playing)));
    let me = players.read(|page| page.extras_account.clone());
    assert_eq!(me.as_deref(), Some(ACCOUNT));
    assert_eq!(
        players
            .read(|page| page.score_line(Some(ACCOUNT), RIVAL))
            .as_deref(),
        Some("You (@alice) 2.5 – 1.5 Rival over 4 games")
    );
    assert!(players.shows(("players-played", 0usize)));
    assert!(!players.shows("rating-speeds-retry"));
    assert_eq!(
        players.actions(),
        [
            Action::Follow,
            Action::Challenge,
            Action::Message,
            Action::Watch
        ]
    );
    // The same name again reads nothing more.
    players.show(RIVAL);
    assert_eq!(players.script.count::<calls::Profile>(), 1);
}

/// Challenge, Watch and an arena played open Play on Lichess, Watch and Tournaments through the
/// shell, never naming them.
#[gpui_kit::test]
fn challenge_watch_and_a_tournament_open_the_other_pages(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-challenge");
    players.click("players-watch");
    players.click(("players-played", 0usize));
    players.on_page(|page, window, cx| page.act(Action::Challenge, window, cx));
    assert_eq!(
        players.opened(),
        [
            format!("Online:{:?}", Link::ChallengePlayer(RIVAL.into())),
            format!("Watch:{:?}", Link::WatchPlayer(RIVAL.into())),
            format!(
                "Tournaments:{:?}",
                Link::Tournament {
                    system: TournamentSystem::Arena,
                    id: ARENA.into(),
                }
            ),
            format!("Online:{:?}", Link::ChallengePlayer(RIVAL.into())),
        ]
    );
}

/// Follow adds the player to the players followed.
#[gpui_kit::test]
fn follow_adds_the_player(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-follow");
    let added = players.script.calls::<calls::AddAccount>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][0].as_str(), Some(RIVAL));
}

/// Message opens a dialog that sends the text typed from the active account.
#[gpui_kit::test]
fn a_message_is_sent_from_the_dialog(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-message");
    assert!(players.shows("message-send"));
    players.drawn(|window, cx| window.input("Good game!", cx));
    players.click("message-send");
    let sent = players.script.calls::<calls::SendMessage>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(sent[0][1].as_str(), Some(RIVAL));
    assert_eq!(sent[0][2].as_str(), Some("Good game!"));
    assert!(!players.shows("message-send"), "the dialog closed");
}

/// A message Lichess refuses for want of a permission asks to connect the account again.
#[gpui_kit::test]
fn a_message_that_needs_a_reconnect_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::SendMessage>(Reply::NeedsReconnect);
    });
    players.show(RIVAL);
    players.click("players-message");
    players.drawn(|window, cx| window.input("Hello", cx));
    players.click("message-send");
    assert!(players.shows("message-reconnect"));
    assert!(players.shows("message-send"), "the dialog stays");
}

/// Block, in the more menu, asks first; then the player is blocked, and Unblock undoes it at
/// once.
#[gpui_kit::test]
fn block_asks_first_and_unblock_does_not(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-more");
    players.click_label("Block");
    assert_eq!(
        players.script.count::<calls::SetRelation>(),
        0,
        "asked first"
    );
    players.click("ok");
    let set = players.script.calls::<calls::SetRelation>();
    assert_eq!(set.len(), 1);
    assert_eq!(set[0][1].as_str(), Some(RIVAL));
    assert_eq!(set[0][2].as_str(), Some("block"));
    assert!(players.read(|page| page.relation.is_some_and(|relation| relation.blocking)));
    players.click("players-more");
    players.click_label("Unblock");
    let set = players.script.calls::<calls::SetRelation>();
    assert_eq!(set.len(), 2, "no question");
    assert_eq!(set[1][2].as_str(), Some("unblock"));
    assert!(players.read(|page| page.relation.is_some_and(|relation| !relation.blocking)));
}

/// A note written in the dialog is saved, and the notes are read again with it.
#[gpui_kit::test]
fn a_note_is_added(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    assert!(players.read(PlayersPage::notes_read));
    players
        .script
        .answer::<calls::PlayerNotes>(Reply::Done(vec![PlayerNote {
            text: "Plays the London".into(),
            date: 0,
        }]));
    players.click("players-note-add");
    players.drawn(|window, cx| window.input("Plays the London", cx));
    players.click("players-note-save");
    let added = players.script.calls::<calls::AddPlayerNote>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][2].as_str(), Some("Plays the London"));
    assert_eq!(
        players.label(("players-note", 0usize)).as_deref(),
        Some("Plays the London")
    );
}

/// Notes Lichess refuses for want of a permission ask to connect again; notes that fail to load
/// can be tried again.
#[gpui_kit::test]
fn notes_that_cannot_be_read_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::PlayerNotes>(Reply::NeedsReconnect);
    });
    players.show(RIVAL);
    assert!(players.shows("players-notes-reconnect"));
    players
        .script
        .fail::<calls::PlayerNotes>("Lichess timed out.");
    players.show("Other");
    assert!(players.shows("players-notes-retry"));
    players
        .script
        .answer::<calls::PlayerNotes>(Reply::Done(Vec::new()));
    players.click("players-notes-retry");
    assert!(players.read(PlayersPage::notes_read));
    assert!(!players.shows("players-notes-retry"));
}

/// An account in kid mode on Lichess sends no messages and keeps no notes: Players offers no
/// Message and neither reads nor shows notes.
#[gpui_kit::test]
fn kid_mode_offers_no_message_and_no_notes(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, true, |_, _| {});
    players.show(RIVAL);
    assert!(players.shows("players-challenge"));
    assert!(!players.shows("players-message"));
    assert!(!players.shows("players-note-add"));
    assert!(!players.read(PlayersPage::notes_read));
    assert_eq!(players.script.count::<calls::PlayerNotes>(), 0);
    assert!(!players.actions().contains(&Action::Message));
}

/// What Lichess does not send beside the profile is said, never shown as none: the online status,
/// the record against you, the speed's record (with Try again), the games (with Try again), the
/// activity and the tournaments.
#[gpui_kit::test]
fn what_lichess_does_not_send_is_said(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script
            .fail::<calls::Presence>("Lichess timed out.")
            .fail::<calls::Crosstable>("Lichess timed out.")
            .fail::<calls::PlayerPerf>("Lichess timed out.")
            .fail::<calls::RecentGames>("Not found.")
            .fail::<calls::Activity>("Lichess timed out.")
            .fail::<calls::PlayedTournaments>("Lichess timed out.");
    });
    players.show(RIVAL);
    let mut failed = players.read(|page| page.extras_failed.clone());
    failed.sort_unstable();
    assert_eq!(failed, ["online status", "your record"]);
    assert!(players.shows("players-stats-retry"));
    assert!(players.shows("players-games-retry"));
    assert!(players.read(|page| page.days_error));
    assert!(players.shows("players-events-retry"));
    assert!(
        !players.actions().contains(&Action::Watch),
        "not known to play"
    );
    players.script.answer::<calls::PlayerPerf>(perf_stats());
    players.click("players-stats-retry");
    assert_eq!(players.label("players-rating").as_deref(), Some("1900"));
    players.script.answer::<calls::RecentGames>(Vec::new());
    players.click("players-games-retry");
    assert!(!players.shows("players-games-retry"));
    players
        .script
        .answer::<calls::PlayedTournaments>(vec![played()]);
    players.click("players-events-retry");
    assert!(players.shows(("players-played", 0usize)));
}

/// A player with rated games whose history Lichess withholds, even rebuilt from their rated
/// games, says so with Try again.
#[gpui_kit::test]
fn a_withheld_rating_history_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::RatingHistory>(Vec::new());
    });
    players.show(RIVAL);
    assert!(players.shows("rating-speeds-retry"));
    // Rebuilt from their rated games, which there were none of.
    let rated = players.script.calls::<calls::RecentGames>();
    assert!(rated.iter().any(|args| args[1].as_bool() == Some(true)));
    let asked = players.script.count::<calls::RatingHistory>();
    players.click("rating-speeds-retry");
    assert_eq!(players.script.count::<calls::RatingHistory>(), asked + 1);
}

/// A name Lichess cannot have is refused without asking; a real one that fails says so and
/// stays in the field to try again.
#[gpui_kit::test]
fn a_player_lookup_checks_the_name_and_survives_a_failed_request(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::Profile>("Lichess could not be reached.");
    });
    players.type_text("!");
    players.press("enter");
    assert_eq!(
        players.label("players-error").as_deref(),
        Some("Lichess usernames are 2–30 letters, digits, - or _")
    );
    assert_eq!(players.script.count::<calls::Profile>(), 0);
    players.clear_field();
    players.type_text("carol");
    players.press("enter");
    assert_eq!(players.script.count::<calls::Profile>(), 1);
    let error = players.label("players-error").unwrap_or_default();
    assert!(
        !error.is_empty() && !error.starts_with("Lichess usernames"),
        "{error}"
    );
    assert_eq!(players.typed(), "carol");
    assert_eq!(players.read(|page| page.username()), None);
}

/// Typing again takes the message about the old text away; emptied, the field lists the players
/// looked up lately, to clear.
#[gpui_kit::test]
fn the_player_search_drops_a_stale_message_and_forgets_recent_names(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |_, cx| {
        kchess_ui_app::prefs::set(
            cx,
            ViewPreference::PlayersRecent(Some(vec!["alice".into(), "bob".into()])),
        );
    });
    players.type_text("!");
    players.press("enter");
    assert!(players.shows("players-error"));
    players.type_text("x");
    assert!(!players.shows("players-error"));
    players.clear_field();
    assert!(players.shows(("players-suggestion", 1usize)));
    players.click("players-recent-clear");
    assert!(!players.shows(("players-suggestion", 0usize)));
    let kept = players
        .app
        .with_window(|_, cx| kchess_ui_app::prefs::get(cx).players_recent.clone());
    assert_eq!(kept, Some(Vec::new()));
}

/// The search offers the name typed under the field, and Enter looks it up; an open player has a
/// way back to the leaderboard, which empties the field.
#[gpui_kit::test]
fn a_player_is_found_and_left_for_the_leaderboard(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.type_text(RIVAL);
    assert_eq!(
        players.label("players-match-typed").as_deref(),
        Some("Look up Rival")
    );
    players.press("enter");
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    players.click("players-back");
    assert!(!players.shows("players-back"));
    assert_eq!(players.typed(), "");
    assert_eq!(players.read(|page| page.username()), None);
    assert!(players.shows(("players-board-row", 0usize)));
}

/// A lookup answered after a later one is dropped: the later player stays.
#[gpui_kit::test]
fn an_earlier_lookup_answering_late_is_dropped(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let hold = players.script.hold::<calls::Profile>();
    players.show("First");
    players.show("Second");
    assert_eq!(hold.held(), 2);
    hold.release_one(1);
    players.app.cx().run_until_parked();
    hold.release_one(0);
    players.app.cx().run_until_parked();
    assert_eq!(
        players.read(|page| page.username()).as_deref(),
        Some("Second")
    );
    assert_eq!(players.typed(), "Second");
}

/// An invalid name searched while a lookup was on its way left that lookup current: its answer
/// showed the old player under the error and put their name back over the typing.
#[gpui_kit::test]
fn an_invalid_search_replaces_the_lookup_on_its_way(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let hold = players.script.hold::<calls::Profile>();
    let (loading, stale) = players.on_page(|page, window, cx| {
        page.lookup(Some("Alice".into()), window, cx);
        let asked = page.profile_loading.current();
        page.lookup(Some("a".into()), window, cx);
        (
            page.profile_loading.busy(),
            page.profile_loading.is_current(asked),
        )
    });
    assert!(!loading && !stale);
    hold.release();
    players.app.cx().run_until_parked();
    assert_eq!(players.read(|page| page.username()), None);
}

/// Switching the account signed in reads the record and relation again, as the new account.
#[gpui_kit::test]
fn another_account_reads_the_record_again(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    assert_eq!(players.script.count::<calls::Crosstable>(), 1);
    players.app.with_account("bob", true);
    players.app.cx().run_until_parked();
    let asked = players.script.calls::<calls::Crosstable>();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1][0].as_str(), Some("bob"));
}

/// A Chess.com player is looked up by the Chess.com pill: their record in their most played
/// speed; a name Chess.com cannot have is refused.
#[gpui_kit::test]
fn a_chesscom_player_is_looked_up(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.click(("players-site", 1usize));
    assert!(!players.shows("players-board"));
    players.type_text("e2e_erin");
    players.press("enter");
    assert!(players.shows("players-chesscom"));
    assert_eq!(
        players.read(PlayersPage::chesscom_record),
        Some(("e2e_erin".to_string(), "rapid", vec!["rapid", "blitz"]))
    );
    assert_eq!(players.read(|page| page.username()), None);
    players
        .script
        .fail::<calls::ChesscomPlayer>("Chess.com has no player by that name.");
    players.clear_field();
    players.type_text("nobody_here");
    players.press("enter");
    assert!(players.shows("players-error"));
    // Back on Lichess, the field is Lichess's again.
    players.click(("players-site", 0usize));
    assert!(players.shows_label("Lichess username"));
    assert!(!players.shows("players-chesscom"));
}

/// A FIDE player's card, opened by id as a link does: their ratings and their history; it
/// replaces a Lichess player, and Leaderboard leaves it.
#[gpui_kit::test]
fn a_fide_card_opens_by_id(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players
        .app
        .with_window(|window, cx| super::open_fide_player(FIDE_ID, window, cx));
    players.app.cx().run_until_parked();
    assert!(players.shows("players-fide-card"));
    assert_eq!(players.read(|page| page.username()), None);
    assert_eq!(players.script.count::<calls::FideRatings>(), 1);
    assert_eq!(players.typed(), "Erigaisi, Arjun");
    players.click("players-back");
    assert!(!players.shows("players-fide-card"));
}

/// A FIDE player FIDE cannot find says so.
#[gpui_kit::test]
fn a_missing_fide_player_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::FidePlayer>("FIDE has no player with that id.");
    });
    players.on_page(|page, window, cx| page.show_fide(1, window, cx));
    assert!(players.shows("players-error"));
    assert!(!players.shows("players-fide-card"));
}

/// A profile link opened elsewhere shows the player, through the shell.
#[gpui_kit::test]
fn a_profile_link_opens_the_player(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players
        .app
        .with_window(|window, cx| super::open_player(RIVAL, window, cx));
    players.app.cx().run_until_parked();
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
}

#[test]
fn usernames_are_checked_before_asking() {
    assert!(is_username("Magnus_C-1"));
    assert!(!is_username("a"));
    assert!(!is_username("two words"));
    assert!(!is_username(&"x".repeat(31)));
}

#[test]
fn played_speeds_come_most_played_first() {
    let profile: LichessUser = serde_json::from_value(json!({ "perfs": {
        "blitz": { "games": 10 },
        "rapid": { "games": 40 },
        "bullet": { "games": 0 },
        "puzzle": { "games": 900 },
    }}))
    .expect("a user");
    let keys: Vec<_> = played_perfs(&profile)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(keys, ["rapid", "blitz"]);
}

#[test]
fn play_time_reads_in_hours_or_minutes() {
    assert_eq!(hours(7200.), "2 h");
    assert_eq!(hours(1500.), "25 min");
}

#[test]
fn titles_are_offered_as_the_board_holds_them() {
    let board = [
        entry("p", Some("GM"), 2500.),
        entry("p", None, 2500.),
        entry("p", Some("IM"), 2500.),
        entry("p", Some("GM"), 2500.),
    ];
    let labels = |chosen: &str| {
        title_choices(&board, chosen)
            .into_iter()
            .map(|choice| choice.label.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels("all"),
        ["All players", "Titled (3)", "GM (2)", "IM (1)"]
    );
    // A saved title the board lacks stays choosable, at none.
    assert_eq!(
        labels("WGM"),
        ["All players", "Titled (3)", "GM (2)", "IM (1)", "WGM (0)"]
    );
    assert!(!title_shown("titled", Some("BOT")));
    assert!(!title_shown("GM", None));
}
