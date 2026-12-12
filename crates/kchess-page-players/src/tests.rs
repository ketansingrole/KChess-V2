//! The Players page over a scripted core, in a shell holding only it: the leaderboards and their
//! title filter, a Lichess player looked up with their record, games, tournaments and notes, the
//! buttons that follow, message, block, challenge and watch them, a Chess.com player and a FIDE
//! card, and the answers that fail or come out of order.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::test::TestQueryExt as _;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, CachedProfile, ChesscomPlayer, Crosstable, FidePlayer, FideRatingHistory,
    FideRatingPoint, LeaderboardEntry, LichessRelation, LichessUser, MessageSent, PerfStats,
    PerfType, PlayedTournament, PresenceReport, RatingSeries, Reply, TopList, UserPresence,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use serde_json::json;

use super::PlayersPage;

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
        settings: kchess_contracts::defaults::default_settings().core(),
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
        .answer::<calls::LoginChecks>(Vec::new())
        .on::<calls::AccountKid>(move |_| Ok(Reply::Done(kid.load(Ordering::SeqCst))))
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::Leaderboard>(board())
        .answer::<calls::TopPlayers>(tops())
        .on::<calls::Profile>(|call| Ok(profile(call.username.as_str())))
        .on::<calls::Presence>(|call| {
            Ok(PresenceReport {
                users: call
                    .usernames
                    .into_vec()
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
                users: [(call.a.to_lowercase(), 2.5), (call.b.to_lowercase(), 1.5)]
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
        .on::<calls::ChesscomPlayer>(|call| Ok(chesscom_player(call.username.as_str())))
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

/// The page as its tests drive it (`PageWindow`).
struct Players(PageWindow<PlayersPage>);

impl std::ops::Deref for Players {
    type Target = PageWindow<PlayersPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Players {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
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
    let size = gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.));
    let mut players = Players(PageWindow::open(app, script, size, PlayersPage::new));
    players.settle();
    players
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Players {
    open_with(cx, false, |_, _| {})
}

impl Players {
    /// Look `name` up on Lichess, as a profile link does.
    fn show(&mut self, name: &str) {
        self.on_page(|page, window, cx| page.show_player(name, window, cx));
    }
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

impl Players {
    fn titles_shown(&mut self) -> Option<String> {
        let titles = kchess_ui::text::players::LEADERBOARD_TITLES.text();
        self.drawn(|window, _| {
            window
                .try_find_by_label(&titles)
                .and_then(|element| element.value().map(str::to_string))
        })
    }
}

#[gpui_kit::test]
fn the_title_filter_relabels_itself_when_the_language_changes(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    use_language_on_this_thread(Some(Language::English));
    let mut players = open(cx);
    let english = players.titles_shown();
    use_language_on_this_thread(Some(Language::German));
    players.in_window(|_, cx| kchess_ui::relabel::announce(cx));
    players.settle();
    let german = players.titles_shown();
    let all_in_german = kchess_ui::text::players::ALL_PLAYERS.text().to_string();
    use_language_on_this_thread(None);
    assert_eq!(english.as_deref(), Some("All players"));
    assert_ne!(all_in_german, "All players");
    assert_eq!(german, Some(all_in_german));
}

#[gpui_kit::test]
fn toolbar_back_returns_from_a_profile_to_the_leaderboard(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let mut players = open(cx);
    players.show(RIVAL);
    players.on_page(|page, window, cx| {
        assert!(page.can_step(-1, cx));
        assert!(!page.can_step(1, cx));
        page.step(-1, window, cx);
        assert!(page.profile.is_none());
        assert!(!page.can_step(-1, cx));
    });
}

#[gpui_kit::test]
fn forward_restores_the_player_from_each_directory(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let mut players = open(cx);
    let round_trip = |players: &mut Players| {
        players.on_page(|page, window, cx| page.step(-1, window, cx));
        players.on_page(|page, window, cx| {
            assert!(page.can_step(1, cx));
            page.step(1, window, cx);
        });
    };
    players.show(RIVAL);
    round_trip(&mut players);
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    players.on_page(|page, window, cx| page.show_fide(FIDE_ID, window, cx));
    round_trip(&mut players);
    assert_eq!(
        players.read(|page| page.fide.as_ref().map(|p| p.id)),
        Some(FIDE_ID)
    );
    players.on_page(|page, window, cx| {
        page.step(-1, window, cx);
        page.choose_fide(false, window, cx);
        page.choose_site(super::GameSite::Chesscom, window, cx);
        page.pick_name(RIVAL.to_string(), window, cx);
    });
    round_trip(&mut players);
    assert_eq!(
        players.read(|page| page.shown_name()).as_deref(),
        Some(RIVAL)
    );
}
