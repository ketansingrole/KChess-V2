use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, Focusable as _};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, ActivityItem, ActivityKind, AppData, CachedProfile, FollowedRatings, FollowedUser,
    FollowingProblem, FollowingReport, GameLibraryOverview, GameRecord, LichessUser,
    PresenceReport, Reply, TimelineEntry, UsageReport, UserPresence,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;

use super::{Action, FriendsPage};

const ACCOUNT: &str = "alice";
const DANA: &str = "dana";
const ERIN: &str = "erin";
const DAY: f64 = 1_761_600_000_000.0;

fn account(username: &str, connected: bool) -> Account {
    Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<Account>>>);

impl Kept {
    fn data(&self) -> AppData {
        AppData {
            settings: kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core,
            accounts: self.0.lock().expect("the accounts").clone(),
            game_count: 0,
        }
    }

    fn add(&self, username: &str) {
        let mut kept = self.0.lock().expect("the accounts");
        if !kept.iter().any(|kept| kept.username == username) {
            kept.push(account(username, false));
        }
    }
}

fn profile(username: &str, blitz: i64, played: i64) -> LichessUser {
    serde_json::from_value(serde_json::json!({
        "username": username,
        "perfs": { "blitz": { "rating": blitz, "games": 10 } },
        "playTime": { "total": played, "tv": 0 },
    }))
    .expect("a profile")
}

fn presence(online: bool, playing: bool) -> UserPresence {
    UserPresence {
        online,
        playing,
        signal: None,
        playing_id: None,
    }
}

fn report(names: &[String], online: &[&str], playing: &[&str]) -> PresenceReport {
    PresenceReport {
        users: names
            .iter()
            .map(|name| {
                let lower = name.to_lowercase();
                let plays = playing.contains(&lower.as_str());
                let on = plays || online.contains(&lower.as_str());
                (lower, presence(on, plays))
            })
            .collect(),
        latency_ms: 40,
    }
}

fn usage() -> UsageReport {
    serde_json::from_value(serde_json::json!({
        "accounts": {},
        "storage": { DANA: { "games": 12, "bytes": 4096, "cacheBytes": 512 } },
        "dbBytes": 0,
    }))
    .expect("a usage report")
}

fn timeline_entry(player: &str, text: &str, date: f64) -> TimelineEntry {
    TimelineEntry {
        date,
        player: player.into(),
        item: ActivityItem {
            kind: ActivityKind::Games,
            text: text.into(),
            username: None,
            game_id: None,
            rating: None,
        },
    }
}

fn followed(username: &str, already_added: bool, dismissed: bool) -> FollowedUser {
    FollowedUser {
        username: username.into(),
        title: None,
        ratings: FollowedRatings {
            blitz: Some(1700),
            ..Default::default()
        },
        followed_by: vec![ACCOUNT.into()],
        already_added,
        dismissed,
    }
}

fn won_once() -> BTreeMap<String, GameRecord> {
    BTreeMap::from([(
        DANA.to_string(),
        GameRecord {
            total: 1,
            win: 1,
            loss: 0,
            draw: 0,
        },
    )])
}

fn script_core(script: &Script, kept: &Kept) {
    let (reads, follows, imports) = (kept.clone(), kept.clone(), kept.clone());
    let (alerts, removes, syncs, clears) = (kept.clone(), kept.clone(), kept.clone(), kept.clone());
    script
        .on::<calls::LoadData>(move |_| Ok(reads.data()))
        .answer::<calls::Usage>(usage())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::SearchPlayers>(Vec::new())
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: None,
            rating_history: None,
            profile_fetched_at: None,
        })
        .on::<calls::Profiles>(|call| {
            Ok(call
                .usernames
                .0
                .iter()
                .map(|name| profile(name, 1900, 600))
                .collect())
        })
        .on::<calls::Presence>(|call| Ok(report(&call.usernames.0, &[], &[DANA])))
        .answer::<calls::GameLibraryOverview>(GameLibraryOverview {
            by_account: BTreeMap::new(),
            versus: won_once(),
        })
        .answer::<calls::Timeline>(vec![
            timeline_entry(DANA, "Played 3 blitz games", DAY),
            timeline_entry(ERIN, "Played 2 rapid games", DAY),
        ])
        .answer::<calls::Following>(FollowingReport {
            users: vec![
                followed("fay", false, false),
                followed("gus", false, true),
                followed(DANA, true, false),
            ],
            problems: Vec::new(),
        })
        .on::<calls::AddAccount>(move |call| {
            follows.add(&call.username.0);
            Ok(follows.data())
        })
        .on::<calls::AddFriends>(move |call| {
            for name in &call.usernames.0 {
                imports.add(name);
            }
            Ok(imports.data())
        })
        .on::<calls::SetGameAlerts>(move |call| {
            for kept in alerts.0.lock().expect("the accounts").iter_mut() {
                if kept.username == call.username.0 {
                    kept.game_alerts = call.on;
                }
            }
            Ok(alerts.data())
        })
        .on::<calls::RemoveAccount>(move |call| {
            removes
                .0
                .lock()
                .expect("the accounts")
                .retain(|kept| kept.username != call.username.0);
            Ok(removes.data())
        })
        .on::<calls::SyncGames>(move |_| Ok(syncs.data()))
        .on::<calls::ClearAccountData>(move |_| Ok(clears.data()))
        .answer::<calls::SetRelation>(Reply::Done(true));
}

struct Friends {
    driver: PageWindow<FriendsPage>,
    kept: Kept,
}

impl std::ops::Deref for Friends {
    type Target = PageWindow<FriendsPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Friends {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn open(cx: &mut gpui_kit::TestAppContext, players: &[&str]) -> Friends {
    let (mut app, script) = Started::scripted(cx);
    let kept = Kept::default();
    kept.0
        .lock()
        .expect("the accounts")
        .push(account(ACCOUNT, true));
    for player in players {
        kept.add(player);
    }
    script_core(&script, &kept);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(2000.));
    let mut driver = PageWindow::open(app, script, size, FriendsPage::new);
    driver.show();
    Friends { driver, kept }
}

impl Friends {
    fn actions(&mut self) -> Vec<Action> {
        let page = self.page.clone();
        self.app.with_window(|_, cx| page.read(cx).actions(cx))
    }

    fn typed(&mut self) -> String {
        let page = self.page.clone();
        self.app
            .with_window(|_, cx| page.read(cx).input.read(cx).value().to_string())
    }

    fn refresh_accounts(&mut self) {
        self.app.with_window(|_, cx| {
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
        });
        self.app.cx().run_until_parked();
    }

    fn type_name(&mut self, name: &str) {
        let input = self.read(|page| page.input.clone());
        self.drawn(|window, cx| {
            input.update(cx, |input, cx| input.set_value(name, window, cx));
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
    }

    fn names(&mut self, count: usize) -> Vec<String> {
        (0..count)
            .map(|row| self.label(("friend-name", row)).unwrap_or_default())
            .collect()
    }
}

struct Players(Rc<RefCell<Vec<String>>>);

impl gpui_kit::Global for Players {}

#[gpui_kit::test]
fn the_followed_players_show_their_presence_ratings_and_record(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN, DANA]);
    assert_eq!(friends.names(2), ["@dana", "@erin"]);
    assert_eq!(
        friends.read(|page| page.record(DANA)).as_deref(),
        Some("1W 0L 0D")
    );
    assert_eq!(friends.read(|page| page.record(ERIN)), None);
    assert!(friends.read(|page| page.online(DANA) && !page.online(ERIN)));
    let blitz = friends.read(|page| {
        page.profiles
            .get(DANA)
            .and_then(|profile| profile.perfs.get("blitz")?.rating)
    });
    assert_eq!(blitz, Some(1900));
    assert!(friends.shows(("friend-watch", 0usize)));
    assert!(!friends.shows(("friend-watch", 1usize)));
    assert!(!friends.shows(("friend-new-games", 1usize)));
    assert_eq!(friends.label("friends-sync").as_deref(), Some("Sync all"));
    for kept in friends.kept.0.lock().expect("the accounts").iter_mut() {
        if kept.username == ERIN {
            kept.last_synced_at = Some(1_761_600_000_000);
            kept.synced_play_time = Some(300);
        }
    }
    friends.refresh_accounts();
    assert!(friends.shows(("friend-new-games", 1usize)));
    assert_eq!(
        friends.label("friends-sync").as_deref(),
        Some("Sync all · 1 new")
    );
}

#[gpui_kit::test]
fn a_long_list_of_followed_players_draws_only_the_rows_in_view(cx: &mut gpui_kit::TestAppContext) {
    let names: Vec<String> = (0..150).map(|n| format!("player{n:03}")).collect();
    let players: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut friends = open(cx, &players);
    let drawn = (0..150usize)
        .filter(|row| friends.shows(("friend-name", *row)))
        .count();
    assert!(drawn > 0, "the rows in view are drawn");
    assert!(drawn < 150, "all 150 rows were drawn");
    assert!(!friends.shows(("friend-name", 149usize)));
    friends.on_page(|page, _, _| {
        page.rows.scroll_to(gpui_kit::ListOffset {
            item_ix: 148,
            offset_in_item: gpui_kit::px(0.),
        })
    });
    friends.settle();
    assert!(friends.shows(("friend-name", 149usize)));
}

#[gpui_kit::test]
fn nobody_followed_offers_the_first_follow(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[]);
    assert!(!friends.shows(("friend-name", 0usize)));
    assert!(!friends.shows("friends-sync"));
    assert!(friends.shows("friends-import"));
    assert_eq!(friends.script.count::<calls::Timeline>(), 0);
    assert_eq!(friends.script.count::<calls::Profiles>(), 0);
    assert_eq!(friends.actions(), [Action::Import]);
}

#[gpui_kit::test]
fn a_name_entered_is_followed_and_synced(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[]);
    friends.type_name("carol");
    assert!(friends.actions().contains(&Action::Follow));
    friends.drawn(|window, cx| window.press("enter", cx));
    friends.app.cx().run_until_parked();
    let added = friends.script.calls::<calls::AddAccount>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][0].as_str(), Some("carol"));
    let synced = friends.script.calls::<calls::SyncGames>();
    assert_eq!(synced.last().expect("a sync")[0].as_str(), Some("carol"));
    let relations = friends.script.calls::<calls::SetRelation>();
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(relations[0][1].as_str(), Some("carol"));
    assert_eq!(friends.names(1), ["@carol"]);
    assert_eq!(friends.typed(), "", "the name was taken");
    assert!(
        friends
            .script
            .calls::<calls::Presence>()
            .iter()
            .any(|args| args[0].to_string().contains("carol"))
    );
}

#[gpui_kit::test]
fn a_follow_that_fails_keeps_the_name(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[]);
    friends
        .script
        .fail::<calls::AddAccount>("Lichess has no player by that name.");
    friends.type_name("nobody");
    friends.on_page(|page, window, cx| page.act(Action::Follow, window, cx));
    assert_eq!(friends.script.count::<calls::AddAccount>(), 1);
    assert_eq!(friends.script.count::<calls::SyncGames>(), 0);
    assert_eq!(friends.typed(), "nobody");
    assert!(!friends.shows(("friend-name", 0usize)));
}

#[gpui_kit::test]
fn a_rows_buttons_open_the_other_pages(cx: &mut gpui_kit::TestAppContext) {
    let opened: Rc<RefCell<Vec<String>>> = Rc::default();
    let mut friends = open(cx, &[DANA]);
    let seen = opened.clone();
    friends.app.with_window(move |_, cx| {
        cx.set_global(kchess_ui_data::player_search::OpenPlayer(|name, _, cx| {
            cx.global::<Players>().0.borrow_mut().push(name.to_string());
        }));
        cx.set_global(Players(seen));
    });
    friends.click(("friend-watch", 0usize));
    friends.click(("friend-challenge", 0usize));
    friends.click(("friend-games", 0usize));
    friends.click(("friend-name", 0usize));
    assert_eq!(
        friends.opened(),
        [
            format!("Watch:{:?}", Link::WatchPlayer(DANA.into())),
            format!("Online:{:?}", Link::ChallengePlayer(DANA.into())),
            format!("History:{:?}", Link::LichessAccount(DANA.into())),
        ]
    );
    assert_eq!(*opened.borrow(), [DANA]);
}

#[gpui_kit::test]
fn games_wait_for_a_players_games(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN]);
    assert_eq!(friends.disabled(("friend-games", 0usize)), Some(true));
}

#[gpui_kit::test]
fn the_bell_switches_a_players_game_alerts(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    assert_eq!(
        friends.label(("friend-alerts", 0usize)).as_deref(),
        Some("Stop alerts when they play")
    );
    friends.click(("friend-alerts", 0usize));
    let set = friends.script.calls::<calls::SetGameAlerts>();
    assert_eq!(set.len(), 1);
    assert_eq!(set[0][0].as_str(), Some(DANA));
    assert_eq!(set[0][1].as_bool(), Some(false));
    assert_eq!(
        friends.label(("friend-alerts", 0usize)).as_deref(),
        Some("Alert me when they play")
    );
}

#[gpui_kit::test]
fn sync_all_downloads_everyones_games(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA, ERIN]);
    friends.click("friends-sync");
    let synced = friends.script.calls::<calls::SyncGames>();
    assert_eq!(synced.len(), 1);
    assert!(synced[0].first().is_none_or(serde_json::Value::is_null));
}

#[gpui_kit::test]
fn remove_asks_then_stops_following(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends.click(("friend-more", 0usize));
    friends.click_label("Remove");
    assert_eq!(
        friends.script.count::<calls::RemoveAccount>(),
        0,
        "asked first"
    );
    friends.click("ok");
    let removed = friends.script.calls::<calls::RemoveAccount>();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0][0].as_str(), Some(DANA));
    let relations = friends.script.calls::<calls::SetRelation>();
    assert_eq!(
        relations.last().expect("an unfollow")[1].as_str(),
        Some(DANA)
    );
    assert!(!friends.shows(("friend-name", 0usize)));
}

#[gpui_kit::test]
fn clear_data_asks_then_clears(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends.click(("friend-more", 0usize));
    friends.click_label("Clear data");
    assert_eq!(
        friends.script.count::<calls::ClearAccountData>(),
        0,
        "asked first"
    );
    friends.click("ok");
    let cleared = friends.script.calls::<calls::ClearAccountData>();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0][0].as_str(), Some(DANA));
    assert_eq!(friends.names(1), ["@dana"]);
}

#[gpui_kit::test]
fn import_adds_the_players_ticked(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends.click("friends-import");
    assert_eq!(friends.script.count::<calls::Following>(), 1);
    assert!(friends.shows(("import-user", 0usize)));
    assert!(!friends.shows(("import-user", 1usize)));
    assert_eq!(friends.disabled("import-add"), Some(true), "nobody ticked");
    friends.click("import-removed");
    assert!(friends.shows(("import-user", 1usize)), "Gus, shown again");
    friends.click(("import-user", 0usize));
    friends.click("import-add");
    let added = friends.script.calls::<calls::AddFriends>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][0], serde_json::json!(["fay"]));
    assert_eq!(friends.script.count::<calls::SyncGames>(), 0);
    assert_eq!(friends.names(2)[1], "@fay");
}

#[gpui_kit::test]
fn an_import_that_fails_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[]);
    friends
        .script
        .fail::<calls::Following>("Lichess could not be reached.");
    friends.click("friends-import");
    let page = friends.page.clone();
    let error = friends
        .app
        .with_window(|_, cx| page.read(cx).import_error(cx));
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("Lichess could not be reached")),
        "{error:?}"
    );
    assert!(!friends.shows(("import-user", 0usize)));

    friends.script.answer::<calls::Following>(FollowingReport {
        users: vec![followed("fay", false, false)],
        problems: vec![FollowingProblem {
            account: "bob".into(),
            message: "Connect again to read who you follow.".into(),
            needs_reconnect: true,
        }],
    });
    friends.drawn(|window, cx| window.press("escape", cx));
    friends.click("friends-import");
    let (error, problems) = friends.app.with_window(|_, cx| {
        let page = page.read(cx);
        (page.import_error(cx), page.import_problems(cx))
    });
    assert_eq!((error, problems), (None, vec!["bob".to_string()]));
    assert!(friends.shows(("import-user", 0usize)));
}

#[gpui_kit::test]
fn the_list_keeps_its_order_as_players_come_online(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA, ERIN]);
    friends
        .script
        .on::<calls::Presence>(|call| Ok(report(&call.usernames.0, &[], &[])));
    friends.on_page(|page, _, cx| page.shown(cx));
    let before = friends.names(2);
    friends.on_page(|page, _, cx| {
        page.presence_arrived([(ERIN.to_string(), presence(true, false))], cx);
        cx.notify();
    });
    assert!(friends.read(|page| page.online(ERIN)));
    assert_eq!(friends.names(2), before, "kept while the page is open");
    friends
        .script
        .on::<calls::Presence>(|call| Ok(report(&call.usernames.0, &[ERIN], &[])));
    friends.on_page(|page, _, cx| page.shown(cx));
    assert_eq!(
        friends.names(2),
        ["@erin", "@dana"],
        "sorted when it opens again"
    );
}

#[gpui_kit::test]
fn a_player_who_comes_online_stays_online(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN]);
    let online_now = Arc::new(AtomicBool::new(false));
    let now = online_now.clone();
    friends.script.on::<calls::Presence>(move |call| {
        let online: &[&str] = if now.load(Ordering::SeqCst) {
            &[ERIN]
        } else {
            &[]
        };
        Ok(report(&call.usernames.0, online, &[]))
    });
    let held = friends.script.hold::<calls::Presence>();
    friends.on_page(|page, _, cx| page.refresh_status(cx));
    online_now.store(true, Ordering::SeqCst);
    friends.on_page(|page, _, cx| page.refresh_status(cx));
    assert_eq!(held.held(), 2);
    held.release_one(1);
    friends.app.cx().run_until_parked();
    assert!(friends.read(|page| page.online(ERIN)));
    held.release_one(0);
    friends.app.cx().run_until_parked();
    assert!(
        friends.read(|page| page.online(ERIN)),
        "an answer from before the player came online was shown over a later one"
    );
}

#[gpui_kit::test]
fn an_earlier_record_does_not_cover_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    let won = Arc::new(AtomicBool::new(false));
    let now = won.clone();
    friends.script.on::<calls::GameLibraryOverview>(move |_| {
        Ok(GameLibraryOverview {
            by_account: BTreeMap::new(),
            versus: if now.load(Ordering::SeqCst) {
                won_once()
            } else {
                BTreeMap::new()
            },
        })
    });
    let held = friends.script.hold::<calls::GameLibraryOverview>();
    friends.on_page(|page, _, cx| page.load_versus(cx));
    won.store(true, Ordering::SeqCst);
    friends.on_page(|page, _, cx| page.load_versus(cx));
    held.release_one(1);
    friends.app.cx().run_until_parked();
    assert_eq!(
        friends.read(|page| page.record(DANA)).as_deref(),
        Some("1W 0L 0D")
    );
    held.release_one(0);
    friends.app.cx().run_until_parked();
    assert_eq!(
        friends.read(|page| page.record(DANA)).as_deref(),
        Some("1W 0L 0D"),
        "a read from before the game was shown over the one after it"
    );
}

#[gpui_kit::test]
fn the_spinner_shows_until_the_latest_profile_read_ends(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    assert!(!friends.read(FriendsPage::loading_profiles));
    let asked = |what: &str| {
        FriendsPage::profile_reads()
            .iter()
            .filter(|line| line.contains(what))
            .count()
    };
    let (lichess, saved) = ("asks Lichess", "asks for the saved profile");
    let first = friends.script.hold::<calls::Profiles>();
    let before = asked(lichess);
    friends.on_page(|page, _, cx| page.reload_profiles(cx));
    assert_eq!(asked(lichess), before + 1, "the first read asked Lichess");
    let second = friends.script.hold::<calls::CachedProfile>();
    let before = asked(saved);
    friends.on_page(|page, _, cx| page.reload_profiles(cx));
    assert_eq!(
        asked(saved),
        before + 1,
        "the second read asked for a saved profile"
    );
    first.release();
    friends.app.cx().run_until_parked();
    assert!(
        friends.read(FriendsPage::loading_profiles),
        "the spinner stopped while the second read still read"
    );
    second.release();
    friends.app.cx().run_until_parked();
    assert!(!friends.read(FriendsPage::loading_profiles));
}

#[gpui_kit::test]
fn the_timeline_shows_what_followed_players_did(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA, ERIN]);
    let (day, line) = friends.drawn(|window, _| {
        let day = window
            .find(ElementId::NamedInteger("friends-timeline-day".into(), 0))
            .bounds();
        let line = window
            .find(ElementId::NamedInteger("friends-timeline-player".into(), 1))
            .bounds();
        (day, line)
    });
    assert!(day.right() < line.left(), "{day:?} {line:?}");
    assert!(
        (day.bottom() - line.bottom()).abs() < gpui_kit::px(4.),
        "{day:?} {line:?}"
    );
    assert!(friends.shows(ElementId::NamedInteger("friends-timeline-player".into(), 2)));
    assert!(!friends.shows("friends-timeline-more"));
}

#[gpui_kit::test]
fn show_more_lengthens_the_timeline(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    let entries: Vec<TimelineEntry> = (0..30)
        .map(|at| {
            let player = if at % 2 == 0 { DANA } else { ERIN };
            timeline_entry(player, &format!("Played game {at}"), DAY)
        })
        .collect();
    friends.script.answer::<calls::Timeline>(entries);
    friends.on_page(|page, _, cx| page.load_timeline(cx));
    let row = |at: u64| ElementId::NamedInteger("friends-timeline-player".into(), at);
    assert!(friends.shows(row(12)));
    assert!(!friends.shows(row(13)));
    friends.click("friends-timeline-more");
    assert!(friends.shows(row(30)));
    assert!(!friends.shows("friends-timeline-more"));
}

#[gpui_kit::test]
fn a_failed_timeline_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends
        .script
        .fail::<calls::Timeline>("Lichess could not be reached.");
    friends.on_page(|page, _, cx| page.load_timeline(cx));
    let retry = friends.drawn(|window, _| window.find("friends-timeline-retry").bounds());
    assert!(retry.size.height >= gpui_kit::px(24.), "{retry:?}");
    friends
        .script
        .answer::<calls::Timeline>(vec![timeline_entry(DANA, "Played 3 blitz games", DAY)]);
    friends.click("friends-timeline-retry");
    assert!(friends.shows(ElementId::NamedInteger("friends-timeline-player".into(), 1)));
    assert!(!friends.shows("friends-timeline-retry"));
}

#[gpui_kit::test]
fn offline_there_is_no_timeline(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    let asked = friends.script.count::<calls::Timeline>();
    friends.app.with_window(|_, cx| {
        let network = cx.new(|_| kchess_ui_app::network::Network {
            online: false,
            pinned: true,
        });
        cx.set_global(kchess_ui_app::network::NetworkHandle(network));
    });
    friends.on_page(|page, _, cx| page.load_timeline(cx));
    assert_eq!(friends.script.count::<calls::Timeline>(), asked);
    assert!(!friends.shows(ElementId::NamedInteger("friends-timeline-player".into(), 1)));
}
