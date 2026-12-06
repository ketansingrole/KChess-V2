//! The Tournaments page over a scripted core, in a shell holding only it: the arena schedule and
//! the teams' Swiss events, an event opened with its standings, results and teams, joining and
//! leaving, creating arenas and Swiss events, an organiser's tools, bulk pairings, the links it
//! follows and sends, and what it shows when Lichess fails or asks to connect again.

use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Pixels, Point, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{
    BulkPairing, Reply, TeamStanding, TournamentDetail, TournamentList, TournamentStanding,
    TournamentSummary, TournamentSystem,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::testing::OnlyPage;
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

struct Tournaments {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<TournamentsPage>,
    shell: Rc<OnlyPage>,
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
    let (window, page) = app.with_window(|_, cx| {
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (window, page) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| TournamentsPage::new(window, cx))
        })
        .expect("a window");
        let window = window
            .downcast::<gpui_kit::base::Root>()
            .expect("the window's root");
        (window, page)
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx()
        .update_window(window.into(), |_, _, cx| {
            page.update(cx, |page, cx| page.shown(cx))
        })
        .expect("the window");
    app.cx().run_until_parked();
    let mut tournaments = Tournaments {
        app,
        script,
        window,
        page,
        shell,
    };
    // Drawn, so the schedule knows its width, and again at it.
    tournaments.drawn(|_, _| ());
    tournaments.drawn(|_, _| ());
    tournaments
}

impl Tournaments {
    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                // What was asked for the next frame runs first, as before a frame in the app.
                window.simulate_next_frame(cx);
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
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

    fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.selected()))
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    /// Press where the element named `label` is drawn, as a pointer would: a dialog's field.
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

    fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        self.app.cx().run_until_parked();
    }

    fn press(&mut self, key: &str) {
        self.drawn(|window, cx| window.press(key, cx));
        self.app.cx().run_until_parked();
    }

    /// Type `text` into the dialog's field labelled `label`, in place of what it holds.
    fn fill_in(&mut self, label: &str, text: &str) {
        self.click_label(label);
        self.press("secondary-a");
        self.type_text(text);
    }

    fn update<R>(
        &mut self,
        work: impl FnOnce(&mut TournamentsPage, &mut gpui_kit::Context<TournamentsPage>) -> R,
    ) -> R {
        let page = self.page.clone();
        self.app
            .cx()
            .update_window(self.window.into(), |_, _, cx| page.update(cx, work))
            .expect("the window")
    }

    fn open_event(&mut self, system: &str, id: &str) {
        self.update(|page, cx| page.show_event(system, id, cx));
        self.app.cx().run_until_parked();
    }

    /// The name of the event shown, once its details came.
    fn shown_name(&mut self) -> Option<String> {
        self.page.read_with(self.app.cx(), |page, _| {
            let detail = page.open.as_ref()?.detail.as_ref()?;
            Some(detail.summary.name.clone())
        })
    }

    /// The page has the keys, as the shell gives them when it shows it.
    fn focus_page(&mut self) {
        let page = self.page.clone();
        self.drawn(|window, cx| page.read(cx).focus.clone().focus(window, cx));
    }

    fn opened(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
    }
}

/// The schedule shows Lichess's arenas, the account's Swiss events beside them, and the filter
/// keeps only what KChess can play. The list is asked for as the active account.
#[gpui_kit::test]
fn the_schedule_lists_the_arenas_and_the_teams_swiss_events(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    assert_eq!(
        page.script.calls::<calls::Tournaments>()[0][0].as_str(),
        Some(ACCOUNT)
    );
    assert!(page.shows("tournaments-legend"));
    let bars: Vec<String> = (1..=2usize)
        .filter_map(|index| page.label(("arena", index)))
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    assert!(
        bars.iter()
            .any(|bar| bar.starts_with("Rapid Arena, 10+5 rated")),
        "{bars:?}"
    );
    assert!(
        bars.iter()
            .any(|bar| bar.starts_with("Hourly Bullet") && bar.ends_with("watch only in KChess")),
        "{bars:?}"
    );
    assert!(
        page.label(("swiss-event", 0usize))
            .is_some_and(|row| row.starts_with("Club Swiss"))
    );
    // All is chosen first; Playable here hides the bullet arena.
    assert_eq!(page.selected(("tournaments-filter", 1usize)), Some(true));
    page.click(("tournaments-filter", 0usize));
    assert_eq!(page.selected(("tournaments-filter", 0usize)), Some(true));
    assert_eq!(page.selected(("tournaments-filter", 1usize)), Some(false));
    assert!(
        page.label(("arena", 1usize))
            .is_some_and(|bar| bar.starts_with("Rapid Arena"))
    );
    assert!(!page.shows(("arena", 2usize)));
    // Only a team leader is offered Create Swiss, and only two connected accounts bulk pairings.
    assert!(!page.shows("tournaments-create-swiss"));
    assert!(!page.shows("tournaments-pairings"));
}

/// The schedule opens on now, once its width is known, not at the hour before it, and only once:
/// scrolled back to its start, it stays there.
#[gpui_kit::test]
fn the_arena_schedule_opens_on_now(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    let offset = |page: &mut Tournaments| {
        page.page
            .read_with(page.app.cx(), |page, _| page.schedule.offset().x)
    };
    assert!(
        offset(&mut page) < gpui_kit::px(0.),
        "the schedule opened at its start"
    );
    page.update(|page, cx| {
        page.schedule
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)));
        cx.notify();
    });
    page.drawn(|_, _| ());
    assert_eq!(offset(&mut page), gpui_kit::px(0.));
}

/// A list that cannot load says so in its place, without the key to a schedule that is not
/// there, and offers Try again there alone (Refresh beside it would be a second button for the
/// same thing); once it loads, Refresh is back.
#[gpui_kit::test]
fn a_list_that_cannot_load_can_be_asked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], false, |script| {
        script.fail::<calls::Tournaments>("Lichess could not be reached.");
    });
    assert!(page.shows("tournaments-error"));
    assert!(!page.shows("tournaments-legend"));
    assert!(!page.shows("tournaments-refresh"));
    page.click("tournaments-try-again");
    assert_eq!(page.script.count::<calls::Tournaments>(), 2);
    assert!(page.shows("tournaments-error"));
    page.script.answer::<calls::Tournaments>(list(false));
    page.click("tournaments-try-again");
    assert!(!page.shows("tournaments-error"));
    assert!(page.shows("tournaments-refresh"));
    assert!(page.shows(("arena", 1usize)));
}

/// Create arena with no account asks to connect, and declining keeps browsing.
#[gpui_kit::test]
fn creating_an_arena_asks_for_an_account_and_can_be_declined(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.click("tournaments-create");
    assert!(page.shows("ok"));
    page.click("cancel");
    assert!(!page.shows("ok"));
    assert!(page.shows("tournaments-create"));
    assert_eq!(page.script.count::<calls::CreateTournament>(), 0);
}

/// An arena on the schedule opens with its standings; Escape goes back to the list, as All
/// tournaments does.
#[gpui_kit::test]
fn an_arena_opens_from_the_schedule_and_escape_goes_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    let rapid = (1..=2usize)
        .find(|index| {
            page.label(("arena", *index))
                .is_some_and(|bar| bar.starts_with("Rapid Arena"))
        })
        .expect("the rapid arena's bar");
    page.click(("arena", rapid));
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some("arena"));
    assert_eq!(asked[0][1].as_str(), Some(ARENA));
    assert_eq!(page.label(("standing", 0usize)).as_deref(), Some("Leader1"));
    assert!(page.shows("tournament-join"));
    page.focus_page();
    page.press("escape");
    assert!(!page.shows("tournament-join"));
    assert!(page.shows(("tournaments-filter", 0usize)));
    page.open_event("arena", ARENA);
    page.click("tournament-back");
    assert!(page.shows(("tournaments-filter", 0usize)));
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

/// The entry code's eye button shows the code and hides it again, and is a full-size target
/// (GPUI Kit's own reveal button is 12 px).
#[gpui_kit::test]
fn the_entry_code_shows_and_hides(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event("arena", ARENA);
    let role = |page: &mut Tournaments| {
        page.drawn(|window, _| window.find_by_label("Tournament entry code").role())
    };
    assert_eq!(role(&mut page), Some(gpui_kit::Role::PasswordInput));
    let height = page.drawn(|window, _| {
        f32::from(
            window
                .find_by_label("Show tournament entry code")
                .bounds()
                .size
                .height,
        )
    });
    assert!(height >= 24., "{height}");
    page.click_label("Show tournament entry code");
    assert_eq!(role(&mut page), Some(gpui_kit::Role::TextInput));
    page.click_label("Hide tournament entry code");
    assert_eq!(role(&mut page), Some(gpui_kit::Role::PasswordInput));
}

/// Joined and paired, Go to your game opens the game on Play on Lichess, and the top game opens
/// on Watch, each by a link: the page names neither.
#[gpui_kit::test]
fn your_game_and_the_top_game_open_by_links(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script.on::<calls::Tournament>(|call| {
        let mut detail = joined(&call.id.0, Some("game0001"));
        detail.extras.featured = Some(
            serde_json::from_value(json!({
                "id": "feat0001",
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "orientation": "white", "lastMove": "e2e4",
                "white": { "name": "Ann", "rating": 2000 },
                "black": { "name": "Ben", "rating": 1990 },
            }))
            .expect("a top game"),
        );
        Ok(detail)
    });
    page.open_event("arena", ARENA);
    page.click("tournament-game");
    page.click("featured-board");
    assert_eq!(
        page.opened(),
        [
            format!("Online:{:?}", Link::OnlineGame("game0001".into())),
            format!("Watch:{:?}", Link::WatchGame("feat0001".into())),
        ]
    );
}

/// A team battle lists its teams, best first, by their names, and is joined with the team chosen
/// of the account's battle teams: Lichess refuses a join without one.
#[gpui_kit::test]
fn a_team_battle_shows_its_teams_and_joins_with_the_chosen_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event("arena", BATTLE);
    assert_eq!(page.label(("team", 0usize)).as_deref(), Some("KChess Club"));
    assert_eq!(page.label(("team", 1usize)).as_deref(), Some("Rivals"));
    assert_eq!(
        page.label(("tournament-battle-team", 1usize)).as_deref(),
        Some("Rivals")
    );
    page.click(("tournament-battle-team", 1usize));
    page.click("tournament-join");
    let joins = page.script.calls::<calls::JoinTournament>();
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0][4].as_str(), Some("kc-rivals"));
}

/// A finished arena shows its results, best first, a page of 25 at a time: the 26th player is on
/// the second page, which asks for every place above it too.
#[gpui_kit::test]
fn a_finished_arena_shows_its_results_by_page(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.open_event("arena", DONE);
    assert_eq!(
        page.label(("standing", 0usize)).as_deref(),
        Some("Finisher1")
    );
    assert_eq!(
        page.label(("standing", 24usize)).as_deref(),
        Some("Finisher25")
    );
    assert!(!page.shows(("standing", 25usize)));
    assert!(
        !page.shows("tournament-join"),
        "a finished arena is not joined"
    );
    page.click("standings-page-2");
    assert_eq!(
        page.label(("standing", 0usize)).as_deref(),
        Some("Finisher26")
    );
    assert_eq!(
        page.label(("standing", 4usize)).as_deref(),
        Some("Finisher30")
    );
    assert!(!page.shows(("standing", 5usize)));
    let asked: Vec<_> = page
        .script
        .calls::<calls::TournamentResults>()
        .iter()
        .map(|args| args[1].as_u64())
        .collect();
    assert_eq!(asked, [Some(25), Some(50)]);
}

/// Results that fail to load say so with Try again, which reads them again.
#[gpui_kit::test]
fn results_that_fail_can_be_asked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.script
        .fail::<calls::TournamentResults>("Lichess could not be reached.");
    page.open_event("arena", DONE);
    assert!(page.shows("tournament-results-retry"));
    assert!(!page.shows(("standing", 0usize)));
    page.script
        .on::<calls::TournamentResults>(|call| Ok(results(call.nb.map_or(100, |nb| nb.0))));
    page.click("tournament-results-retry");
    assert!(!page.shows("tournament-results-retry"));
    assert_eq!(
        page.label(("standing", 0usize)).as_deref(),
        Some("Finisher1")
    );
}

/// An event that cannot be read says why in its place, and offers nothing to do with it.
#[gpui_kit::test]
fn an_event_that_fails_to_load_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script
        .fail::<calls::Tournament>("Lichess could not be reached.");
    page.open_event("arena", ARENA);
    let error = page.page.read_with(page.app.cx(), |page, _| {
        page.open.as_ref().and_then(|open| open.error.clone())
    });
    assert!(error.is_some());
    assert!(!page.shows("tournament-event-loading"));
    assert!(!page.shows("tournament-join"));
    assert!(page.shows("tournament-back"));
}

/// A tournament left before its details came: they arrive late, while another is open, and are
/// not shown as that one's (each tournament opened counts its requests from 1).
#[gpui_kit::test]
fn a_late_reply_for_another_tournament_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    let held = page.script.hold::<calls::Tournament>();
    page.open_event("arena", "late0001");
    page.open_event("arena", "second01");
    assert_eq!(held.held(), 2);
    held.release_one(0);
    page.drawn(|_, _| ());
    assert_eq!(
        page.shown_name(),
        None,
        "the first arena shown as the second"
    );
    held.release();
    page.drawn(|_, _| ());
    assert_eq!(page.shown_name().as_deref(), Some("Second Arena"));
}

/// A link to a tournament from another page, as a team's events on Teams follow one, opens it.
#[gpui_kit::test]
fn a_link_to_a_tournament_opens_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.drawn(|window, cx| {
        let link = Link::Tournament {
            system: TournamentSystem::Swiss,
            id: SWISS.into(),
        };
        kchess_ui_nav::link::follow(link, window, cx)
    });
    page.drawn(|_, _| ());
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some("swiss"));
    assert_eq!(asked[0][1].as_str(), Some(SWISS));
    assert_eq!(page.shown_name().as_deref(), Some("Club Swiss"));
    // The account made it: its tools are offered.
    assert!(page.shows("tournament-edit"));
    assert!(page.shows("tournament-next-round"));
}

/// A link to a tournament by its id alone, as a finished game's Tournament on Play on Lichess
/// follows one, opens it as a Swiss event when the list has it as one, else as an arena.
#[gpui_kit::test]
fn a_link_to_a_tournament_by_id_opens_it_as_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    for id in [SWISS, ARENA] {
        page.drawn(|window, cx| {
            kchess_ui_nav::link::follow(Link::TournamentById(id.into()), window, cx)
        });
        page.drawn(|_, _| ());
    }
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0][0].as_str(), Some("swiss"));
    assert_eq!(asked[0][1].as_str(), Some(SWISS));
    assert_eq!(asked[1][0].as_str(), Some("arena"));
    assert_eq!(asked[1][1].as_str(), Some(ARENA));
    assert_eq!(page.shown_name().as_deref(), Some("Rapid Arena"));
}

/// Create arena makes one with the settings chosen and shows it, the list read again.
#[gpui_kit::test]
fn create_arena_makes_one_and_shows_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.click("tournaments-create");
    page.fill_in("Name", "Thursday Arena");
    page.click("arena-create");
    let made = page.script.calls::<calls::CreateTournament>();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(made[0][1]["name"].as_str(), Some("Thursday Arena"));
    assert!(!page.shows("arena-create"), "the dialog closed");
    assert_eq!(page.script.count::<calls::Tournaments>(), 2);
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(
        asked.last().expect("the new arena")[1].as_str(),
        Some("new00001")
    );
}

/// The Swiss events of the account's teams are listed, and a team leader's Create Swiss makes one
/// for the team it leads.
#[gpui_kit::test]
fn create_swiss_makes_one_for_the_team_led(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], true);
    assert!(page.shows(("swiss-event", 0usize)));
    page.click("tournaments-create-swiss");
    page.fill_in("Name", "Thursday Swiss");
    page.click(("swiss", 2usize));
    let made = page.script.calls::<calls::CreateSwiss>();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(made[0][1].as_str(), Some("kc-club"));
    assert_eq!(made[0][2]["name"].as_str(), Some("Thursday Swiss"));
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(
        asked.last().expect("the new event")[0].as_str(),
        Some("swiss")
    );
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

/// A join Lichess refuses because the account must connect again says so on the page; the event
/// is still not joined.
#[gpui_kit::test]
fn a_refused_join_asks_to_connect_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script
        .answer::<calls::JoinTournament>(Reply::NeedsReconnect);
    page.open_event("arena", ARENA);
    page.click("tournament-join");
    assert!(page.shows("tournaments-reconnect"));
    assert!(page.shows("tournament-join"));
}

/// A join that fails is said, and Join is offered again.
#[gpui_kit::test]
fn a_failed_join_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script
        .fail::<calls::JoinTournament>("Lichess could not be reached.");
    page.open_event("arena", ARENA);
    page.click("tournament-join");
    let error = page
        .page
        .read_with(page.app.cx(), |page, _| page.acting.error().cloned());
    assert!(error.is_some());
    assert!(!page.shows("tournaments-reconnect"));
    assert_ne!(
        page.drawn(|window, _| window.find("tournament-join").disabled()),
        Some(true)
    );
    page.script
        .answer::<calls::JoinTournament>(Reply::Done(true));
    page.click("tournament-join");
    assert_eq!(page.script.count::<calls::JoinTournament>(), 2);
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

/// Bulk pairings that Lichess refuses until the account connects again say so in the dialog.
#[gpui_kit::test]
fn bulk_pairings_refused_ask_to_connect_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[ACCOUNT, SECOND], false, |script| {
        script.answer::<calls::BulkPairings>(Reply::NeedsReconnect);
    });
    page.click("tournaments-pairings");
    assert!(page.shows("bulk-reconnect"));
    assert!(!page.shows(("bulk-cancel", 0usize)));
}
