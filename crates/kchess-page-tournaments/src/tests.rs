//! The Tournaments page over a scripted core, in a shell holding only it: the arena schedule and
//! the teams' Swiss events, an event opened with its standings, results and teams, joining and
//! leaving, creating arenas and Swiss events, an organiser's tools, bulk pairings, the links it
//! follows and sends, and what it shows when Lichess fails or asks to connect again.

use kchess_contracts::calls;
use kchess_contracts::types::{
    BulkPairing, Reply, TeamStanding, TournamentDetail, TournamentList, TournamentStanding,
    TournamentSummary,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use serde_json::{Value, json};

use super::TournamentsPage;

const ACCOUNT: &str = "alice";
const SECOND: &str = "bob";
/// A running arena anyone may join.
const ARENA: &str = "arena001";
/// An arena that starts later, which KChess cannot play.
const LATER: &str = "arena002";
/// A finished arena with 30 players.
const DONE: &str = "done0001";
/// A team battle the account made, between two of its teams.
const BATTLE: &str = "battle01";
/// The club's Swiss event, which the account made.
const SWISS: &str = "swiss001";

fn now() -> i64 {
    kchess_games::now_ms()
}

/// An event as a list names it.
fn summary(id: &str, system: &str, name: &str, status: &str) -> Value {
    json!({
        "id": id, "system": system, "name": name, "status": status,
        "variant": "standard", "variantName": "Standard", "rated": true,
        "clock": { "limit": 600, "increment": 5 }, "minutes": 90, "nbPlayers": 12,
        "startsAt": now() - 50 * 60_000, "playable": true, "perf": "rapid",
    })
}

/// What `Tournaments` answers: two arenas, one running and one later that KChess cannot play,
/// and the club's Swiss event; with `leader`, the account leads the club.
fn list(leader: bool) -> TournamentList {
    let mut later = summary(LATER, "arena", "Hourly Bullet", "created");
    later["startsAt"] = json!(now() + 60 * 60_000);
    later["playable"] = json!(false);
    later["clock"] = json!({ "limit": 60, "increment": 0 });
    let mut swiss = summary(SWISS, "swiss", "Club Swiss", "started");
    swiss["team"] = json!({ "id": "kc-club", "name": "KChess Club" });
    let mut list = json!({
        "arenas": [summary(ARENA, "arena", "Rapid Arena", "started"), later],
        "swiss": [swiss],
        "problems": [],
    });
    if leader {
        list["ledTeams"] = json!([{ "id": "kc-club", "name": "KChess Club" }]);
    }
    serde_json::from_value(list).expect("a list")
}

/// One event's details, as `Tournament` answers for `id`.
fn detail(id: &str) -> TournamentDetail {
    let mut detail = match id {
        DONE => {
            let mut done = summary(DONE, "arena", "Finished Arena", "finished");
            done["nbPlayers"] = json!(30);
            done
        }
        BATTLE => {
            let mut battle = summary(BATTLE, "arena", "Club Battle", "created");
            battle["createdBy"] = json!(ACCOUNT);
            battle["startsAt"] = json!(now() + 2 * 3_600_000);
            battle["teamBattle"] = json!({
                "teams": [
                    { "id": "kc-club", "name": "KChess Club" },
                    { "id": "kc-rivals", "name": "Rivals" },
                ],
                "nbLeaders": 5,
                "joinWith": ["kc-club", "kc-rivals"],
            });
            battle
        }
        SWISS => {
            let mut swiss = summary(SWISS, "swiss", "Club Swiss", "started");
            swiss["createdBy"] = json!(ACCOUNT);
            swiss
        }
        "late0001" => summary(id, "arena", "Late Arena", "started"),
        "second01" => summary(id, "arena", "Second Arena", "started"),
        id => summary(id, "arena", "Rapid Arena", "started"),
    };
    detail["standing"] = json!([{ "rank": 1, "name": "Leader1", "score": 9 }]);
    serde_json::from_value(detail).expect("a tournament")
}

/// `detail(id)` with the account in it, playing `game`.
fn joined(id: &str, game: Option<&str>) -> TournamentDetail {
    let mut joined = detail(id);
    joined.me = Some(kchess_contracts::types::TournamentMe {
        rank: None,
        withdraw: false,
        game_id: game.map(str::to_string),
    });
    joined
}

/// A finished arena's first `nb` places.
fn results(nb: u64) -> Vec<TournamentStanding> {
    (1..=nb.min(30))
        .map(|rank| {
            serde_json::from_value(json!({
                "rank": rank, "name": format!("Finisher{rank}"), "score": 40 - rank,
            }))
            .expect("a place")
        })
        .collect()
}

fn battle_teams() -> Vec<TeamStanding> {
    serde_json::from_value(json!([
        { "rank": 1, "id": "kc-club", "score": 30, "players": [{ "name": "Member01" }] },
        { "rank": 2, "id": "kc-rivals", "score": 12, "players": [] },
    ]))
    .expect("the teams")
}

fn created(id: &str, system: &str, name: &str) -> TournamentSummary {
    serde_json::from_value(summary(id, system, name, "created")).expect("an event")
}

/// A bulk pairing of one game between the two accounts, not yet paired.
fn pending_pairing() -> BulkPairing {
    let later = now() + 3_600_000;
    serde_json::from_value(json!({
        "id": "BulkLate", "games": [{ "id": "kcLateG0", "white": ACCOUNT, "black": SECOND }],
        "variant": "standard", "clock": { "limit": 600, "increment": 0 }, "rated": false,
        "pairAt": later, "scheduledAt": later,
    }))
    .expect("a pairing")
}

/// What the page reads and writes, answered as Lichess would.
fn script_lichess(script: &Script, leader: bool) {
    script
        .answer::<calls::Tournaments>(list(leader))
        .answer::<calls::JoinedTournaments>(Vec::new())
        .on::<calls::Tournament>(|call| Ok(detail(&call.id.0)))
        .on::<calls::TournamentResults>(|call| Ok(results(call.nb.map_or(100, |nb| nb.0))))
        .answer::<calls::TournamentTeams>(battle_teams())
        .answer::<calls::JoinTournament>(Reply::Done(true))
        .answer::<calls::LeaveTournament>(Reply::Done(true))
        .answer::<calls::TerminateTournament>(Reply::Done(true))
        .on::<calls::CreateTournament>(|call| {
            let name = call.arena.name.unwrap_or_default();
            Ok(Reply::Done(created("new00001", "arena", &name)))
        })
        .on::<calls::UpdateTournament>(|call| {
            Ok(Reply::Done(created(&call.id.0, "arena", "Edited")))
        })
        .on::<calls::CreateSwiss>(|call| {
            let name = call.swiss.name.unwrap_or_default();
            Ok(Reply::Done(created("newswis1", "swiss", &name)))
        })
        .answer::<calls::BulkPairings>(Reply::Done(vec![pending_pairing()]))
        .on::<calls::CreateBulkPairing>(|_| Ok(Reply::Done(pending_pairing())))
        .answer::<calls::CancelBulkPairing>(Reply::Done(true));
}

/// The page as its tests drive it (`PageWindow`).
struct Tournaments(PageWindow<TournamentsPage>);

impl std::ops::Deref for Tournaments {
    type Target = PageWindow<TournamentsPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Tournaments {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// `open_with`, Lichess answering as `script_lichess` does.
fn open(cx: &mut gpui_kit::TestAppContext, accounts: &[&str], leader: bool) -> Tournaments {
    open_with(cx, accounts, leader, |_| {})
}

/// The page in a window of its own, tall enough to show an event whole, in a shell holding only
/// it, over a scripted core whose Lichess answers as `script_lichess` does and then as `change`
/// says; `accounts` are the connected accounts, the first the active one, and with `leader` it
/// leads the club. The page is shown as the sidebar shows it, and drawn.
fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    accounts: &[&str],
    leader: bool,
    change: impl FnOnce(&Script),
) -> Tournaments {
    let (mut app, script) = Started::scripted(cx);
    script_lichess(&script, leader);
    change(&script);
    app.cx().run_until_parked();
    if !accounts.is_empty() {
        let accounts: Vec<_> = accounts
            .iter()
            .map(|name| kchess_contracts::types::Account {
                username: name.to_string(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect();
        app.with_window(|_, cx| {
            let settings = kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core;
            kchess_ui_app::accounts::handle(cx).update(cx, |data, cx| {
                data.data = Some(kchess_contracts::types::AppData {
                    settings,
                    accounts,
                    game_count: 0,
                });
                cx.notify();
            });
        });
    }
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.));
    let mut tournaments =
        Tournaments(PageWindow::open(app, script, size, TournamentsPage::new).with_next_frame());
    tournaments.on_page(|page, _, cx| page.shown(cx));
    // Drawn, so the schedule knows its width, and again at it.
    tournaments.drawn(|_, _| ());
    tournaments.drawn(|_, _| ());
    tournaments
}

impl Tournaments {
    /// Type `text` into the dialog's field labelled `label`, in place of what it holds.
    fn fill_in(&mut self, label: &str, text: &str) {
        self.click_label(label);
        self.press("secondary-a");
        self.type_text(text);
    }

    fn open_event(&mut self, system: &str, id: &str) {
        self.on_page(|page, _, cx| page.show_event(system, id, cx));
    }
}

/// Return in the entry code joins with that code, as the Join button does; Escape in the field
/// leaves the event open. Joined, the arena offers Pause, which leaves it.
#[gpui_kit::test]
fn the_entry_code_joins_and_pause_leaves(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event("arena", ARENA);
    page.click_label("Tournament entry code");
    page.type_text("open-sesame");
    page.press("escape");
    assert!(page.shows("tournament-join"));
    // Lichess has the account in it once it joined.
    page.script
        .on::<calls::Tournament>(|call| Ok(joined(&call.id.0, None)));
    page.press("enter");
    let joins = page.script.calls::<calls::JoinTournament>();
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0][1].as_str(), Some(ARENA));
    assert_eq!(joins[0][2].as_str(), Some(ACCOUNT));
    assert_eq!(joins[0][3].as_str(), Some("open-sesame"));
    assert!(
        joins[0][4].is_null(),
        "no team for an arena that is no battle"
    );
    assert_eq!(page.label("tournament-leave").as_deref(), Some("Pause"));
    page.script
        .on::<calls::Tournament>(|call| Ok(detail(&call.id.0)));
    page.click("tournament-leave");
    let leaves = page.script.calls::<calls::LeaveTournament>();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0][1].as_str(), Some(ARENA));
    assert!(page.shows("tournament-join"));
}

/// The account's own arena offers Edit, which saves its settings, and Cancel event, which asks
/// first and then ends it; someone else's offers neither.
#[gpui_kit::test]
fn an_organiser_edits_and_cancels_their_arena(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event("arena", ARENA);
    assert!(!page.shows("tournament-edit"));
    assert!(!page.shows("tournament-end"));
    page.open_event("arena", BATTLE);
    page.click("tournament-edit");
    page.fill_in("Name", "Renamed Club");
    page.click("arena-create");
    let edits = page.script.calls::<calls::UpdateTournament>();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0][1].as_str(), Some(BATTLE));
    assert_eq!(edits[0][2]["name"].as_str(), Some("Renamed Club"));
    page.click("tournament-end");
    assert_eq!(
        page.script.count::<calls::TerminateTournament>(),
        0,
        "asked first"
    );
    page.click("ok");
    let ends = page.script.calls::<calls::TerminateTournament>();
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0][1].as_str(), Some(BATTLE));
}

/// Bulk pairings between two connected accounts: a pairing not yet paired is cancelled once
/// confirmed, and a new one schedules a game between them with the rules chosen.
#[gpui_kit::test]
fn bulk_pairings_cancel_and_schedule(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT, SECOND], false);
    page.click("tournaments-pairings");
    assert_eq!(
        page.script.calls::<calls::BulkPairings>()[0][0].as_str(),
        Some(ACCOUNT)
    );
    page.click(("bulk-cancel", 0usize));
    assert_eq!(
        page.script.count::<calls::CancelBulkPairing>(),
        0,
        "asked first"
    );
    page.click("ok");
    let cancels = page.script.calls::<calls::CancelBulkPairing>();
    assert_eq!(cancels.len(), 1);
    assert_eq!(cancels[0][1].as_str(), Some("BulkLate"));
    page.click("bulk-new");
    page.click("bulk-rule-noAbort");
    page.click("bulk-schedule");
    let made = page.script.calls::<calls::CreateBulkPairing>();
    assert_eq!(made.len(), 1);
    let pairing = &made[0][1];
    assert_eq!(
        pairing["pairs"],
        json!([{ "white": ACCOUNT, "black": SECOND }])
    );
    assert_eq!(pairing["rules"], json!(["noAbort"]));
    assert!(!page.shows("bulk-schedule"), "back to the list");
    assert!(page.shows(("bulk-cancel", 0usize)));
}

#[gpui_kit::test]
fn a_finished_arena_draws_one_page_of_results_after_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event("arena", DONE);
    assert!(page.shows(("standing", 24usize)));
    assert!(!page.shows(("standing", 25usize)));
    page.on_page(|page, _, cx| page.go_to_page(2, cx));
    page.settle();
    assert!(page.shows(("standing", 4usize)));
    assert!(!page.shows(("standing", 5usize)));
    page.on_page(|page, _, cx| page.go_to_page(1, cx));
    page.settle();
    assert_eq!(
        page.script.count::<calls::TournamentResults>(),
        2,
        "the first page is read from the rows already held"
    );
    assert!(page.shows(("standing", 24usize)));
    assert!(!page.shows(("standing", 25usize)));
}
