//! The Teams page over a scripted core, in a shell holding only it: the teams found and the
//! account's own, a team opened with its members, events and messages, joining and leaving, a
//! leader's tools, and what the page shows when Lichess fails or asks to connect again.

use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, Focusable as _, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{
    LichessTeam, Reply, TeamJoinRequest, TeamList, TeamMember, TeamUpdate, TeamUpdatePage,
    TournamentSummary,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::testing::OnlyPage;
use serde_json::json;

use super::TeamsPage;

const ACCOUNT: &str = "alice";
const CLUB: &str = "kchess-club";
const QUIET: &str = "quiet-bishops";

fn team(id: &str, name: &str, members: u64) -> LichessTeam {
    LichessTeam {
        id: id.into(),
        name: name.into(),
        description: Some("We play on Thursdays.".into()),
        leaders: vec!["leader".into()],
        nb_members: members,
        open: true,
        joined: None,
        requested: None,
    }
}

/// The club as the account sees it: a member, and as `leader`, one of its leaders.
fn club(leader: bool) -> LichessTeam {
    let mut club = team(CLUB, "KChess Club", 25);
    club.joined = Some(true);
    if leader {
        club.leaders.push(ACCOUNT.into());
    }
    club
}

fn list(teams: Vec<LichessTeam>, page: u32, pages: u32) -> TeamList {
    TeamList {
        total: teams.len() as u64,
        teams,
        page,
        pages,
    }
}

fn messages() -> TeamUpdatePage {
    TeamUpdatePage {
        updates: vec![TeamUpdate {
            id: "u1".into(),
            team: None,
            sender: "leader".into(),
            text: "Club Swiss tonight".into(),
            date: 0,
            seen: false,
        }],
        page: 1,
        pages: 1,
    }
}

fn arena() -> TournamentSummary {
    serde_json::from_value(json!({
        "id": "arena1", "system": "arena", "name": "Club Arena", "status": "created",
        "variant": "standard", "variantName": "Standard", "rated": true,
        "clock": { "limit": 180, "increment": 2 }, "nbPlayers": 12, "startsAt": 0,
        "playable": true,
    }))
    .expect("an arena")
}

/// What the page reads, answered: two pages of popular teams (the club on the first, the quiet
/// one on the second, which a search for "quiet" finds alone), the account's teams and messages,
/// and the club's members, events, requests and messages.
fn script_lichess(script: &Script, leader: bool) {
    script
        .on::<calls::SearchTeams>(|call| {
            let text = call.text.map(|text| text.0).unwrap_or_default();
            let page = call.page.map_or(1, |page| page.0);
            Ok(if text == "quiet" || page == 2 {
                list(vec![team(QUIET, "Quiet Bishops", 2)], page as u32, 2)
            } else {
                list(vec![team(CLUB, "KChess Club", 25)], 1, 2)
            })
        })
        .answer::<calls::TeamsOf>(vec![club(leader)])
        .answer::<calls::TeamUpdates>(Reply::Done(messages()))
        .on::<calls::Team>(move |call| {
            Ok(match call.id.0.as_str() {
                CLUB => club(leader),
                QUIET => LichessTeam {
                    open: false,
                    ..team(QUIET, "Quiet Bishops", 2)
                },
                id => team(id, "Open Rooks", 3),
            })
        })
        .answer::<calls::TeamTournaments>(vec![arena()])
        .answer::<calls::TeamMembers>(vec![
            TeamMember {
                name: "Member01".into(),
                title: None,
                joined_at: Some(0),
            },
            TeamMember {
                name: ACCOUNT.into(),
                title: None,
                joined_at: Some(0),
            },
        ])
        .answer::<calls::TeamRequests>(Reply::Done(vec![TeamJoinRequest {
            name: "hopeful".into(),
            message: Some("I play every Thursday".into()),
            date: 0,
        }]))
        .answer::<calls::JoinTeam>(Reply::Done(true))
        .answer::<calls::LeaveTeam>(Reply::Done(true))
        .answer::<calls::AnswerTeamRequest>(Reply::Done(true))
        .answer::<calls::KickTeamMember>(Reply::Done(true))
        .answer::<calls::MessageTeam>(Reply::Done(true));
}

struct Teams {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<TeamsPage>,
    shell: Rc<OnlyPage>,
}

/// The page in a window of its own, tall enough to show a team whole, in a shell holding only
/// it, over a scripted core whose Lichess answers as `script_lichess` does; with `account`, the
/// active account is alice, and a leader of the club with `leader`. The page is shown as the
/// sidebar shows it.
fn open(cx: &mut gpui_kit::TestAppContext, account: bool, leader: bool) -> Teams {
    let (mut app, script) = Started::scripted(cx);
    script_lichess(&script, leader);
    app.cx().run_until_parked();
    if account {
        app.with_window(|_, cx| {
            let settings = kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core;
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
                accounts.data = Some(kchess_contracts::types::AppData {
                    settings,
                    accounts: vec![kchess_contracts::types::Account {
                        username: ACCOUNT.into(),
                        connected: true,
                        last_synced_at: None,
                        synced_play_time: None,
                        game_alerts: true,
                    }],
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
            cx.new(|cx| TeamsPage::new(window, cx))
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
    Teams {
        app,
        script,
        window,
        page,
        shell,
    }
}

impl Teams {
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

    fn open_team(&mut self, id: &str) {
        let page = self.page.clone();
        self.app
            .cx()
            .update_window(self.window.into(), |_, _, cx| {
                page.update(cx, |page, cx| page.show_team(id, cx))
            })
            .expect("the window");
        self.app.cx().run_until_parked();
    }
}

/// The page lists Lichess's most popular teams, a page at a time.
#[gpui_kit::test]
fn the_most_popular_teams_are_listed_a_page_at_a_time(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, false, false);
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("KChess Club, 25 members")
    );
    teams.click("teams-found-page-2");
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("Quiet Bishops, 2 members")
    );
    let pages: Vec<_> = teams
        .script
        .calls::<calls::SearchTeams>()
        .iter()
        .map(|args| args[1].as_u64())
        .collect();
    assert_eq!(pages, [Some(1), Some(2)]);
    // No account: neither its teams nor its messages are asked for.
    assert_eq!(teams.script.count::<calls::TeamsOf>(), 0);
    assert!(!teams.shows("teams-updates-reconnect"));
}

/// A search lists the teams it finds, and emptied, lists the most popular again.
#[gpui_kit::test]
fn a_search_finds_teams_by_name(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, false, false);
    let search = teams
        .page
        .read_with(teams.app.cx(), |page, _| page.search.clone());
    teams.drawn(|window, cx| {
        search.update(cx, |search, cx| search.set_value("quiet", window, cx));
        search.read(cx).focus_handle(cx).focus(window, cx);
    });
    teams.drawn(|window, cx| window.press("enter", cx));
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("Quiet Bishops, 2 members")
    );
    assert!(!teams.shows(("teams-found", 1usize)));
    assert_eq!(
        teams
            .script
            .calls::<calls::SearchTeams>()
            .last()
            .expect("a search")[0]
            .as_str(),
        Some("quiet")
    );
    teams.drawn(|window, cx| window.press("secondary-a", cx));
    teams.drawn(|window, cx| window.press("backspace", cx));
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("KChess Club, 25 members")
    );
}

/// A team opens with its members and its events; an event opens on Tournaments and a member
/// on Players, neither page named, and Back returns to the lists.
#[gpui_kit::test]
fn a_team_shows_its_members_and_events(cx: &mut gpui_kit::TestAppContext) {
    let opened: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
    let mut teams = open(cx, false, false);
    let seen = opened.clone();
    teams.app.with_window(move |_, cx| {
        cx.set_global(kchess_ui_board::player_search::OpenPlayer(|name, _, cx| {
            cx.global::<Players>().0.borrow_mut().push(name.to_string());
        }));
        cx.set_global(Players(seen));
    });
    teams.click(("teams-found", 0usize));
    assert!(teams.shows(("teams-member", 0usize)));
    assert!(
        teams
            .label(("teams-event", 0usize))
            .is_some_and(|label| label.starts_with("Club Arena, 3+2 rated, 12 players"))
    );
    // Without an account, joining is not offered.
    assert!(!teams.shows("teams-join"));
    teams.click(("teams-event", 0usize));
    teams.click(("teams-member-name", 0usize));
    assert_eq!(
        *teams.shell.opened.borrow(),
        [format!(
            "Tournaments:{:?}",
            Link::Tournament {
                system: kchess_contracts::types::TournamentSystem::Arena,
                id: "arena1".into()
            }
        )]
    );
    assert_eq!(*opened.borrow(), ["Member01"]);
    teams.click("teams-back");
    assert!(teams.shows(("teams-found", 0usize)));
}

/// Where the test's `OpenPlayer` writes the players it was asked to open.
struct Players(Rc<std::cell::RefCell<Vec<String>>>);

impl gpui_kit::Global for Players {}

/// Join puts the account in a team anyone may join at once.
#[gpui_kit::test]
fn join_enters_an_open_team(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team("open-rooks");
    // Lichess has the account in the team once it joined.
    teams.script.answer::<calls::Team>(LichessTeam {
        joined: Some(true),
        ..team("open-rooks", "Open Rooks", 4)
    });
    teams.click("teams-join");
    let joins = teams.script.calls::<calls::JoinTeam>();
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(joins[0][1].as_str(), Some("open-rooks"));
    assert!(joins[0][2].is_null(), "no message for an open team");
    assert!(teams.shows("teams-leave"));
}

/// A team whose leaders review who joins asks for a message, sends it with the request, and
/// shows the request as sent.
#[gpui_kit::test]
fn joining_a_reviewed_team_sends_a_message(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team(QUIET);
    teams.click("teams-join");
    assert_eq!(teams.script.count::<calls::JoinTeam>(), 0, "asked first");
    // Lichess has the request once it is sent.
    teams.script.answer::<calls::Team>(LichessTeam {
        open: false,
        requested: Some(true),
        ..team(QUIET, "Quiet Bishops", 2)
    });
    teams.click_label("Message to the leaders");
    teams.type_text("I play in the club every Thursday night");
    teams.click("team-join-send");
    let joins = teams.script.calls::<calls::JoinTeam>();
    assert_eq!(joins.len(), 1);
    assert_eq!(
        joins[0][2].as_str(),
        Some("I play in the club every Thursday night")
    );
    assert!(teams.shows("teams-requested"));
}

/// Leave asks first, then takes the account out of the team.
#[gpui_kit::test]
fn leave_asks_then_leaves(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team(CLUB);
    teams.click("teams-leave");
    assert_eq!(teams.script.count::<calls::LeaveTeam>(), 0, "asked first");
    teams.click("ok");
    let leaves = teams.script.calls::<calls::LeaveTeam>();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0][1].as_str(), Some(CLUB));
}

/// A leader sees who asked to join, with their message, and accepts or declines them.
#[gpui_kit::test]
fn a_leader_answers_requests_to_join(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, true);
    teams.open_team(CLUB);
    assert!(teams.drawn(|window, _| window.try_find_by_label("@hopeful").is_some()));
    teams.click(("teams-accept", 0usize));
    let answers = teams.script.calls::<calls::AnswerTeamRequest>();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0][2].as_str(), Some("hopeful"));
    assert_eq!(answers[0][3].as_bool(), Some(true));
    // Answered, the request leaves the list; read again, it is back to decline.
    assert!(!teams.shows(("teams-accept", 0usize)));
    teams.open_team(CLUB);
    teams.click(("teams-decline", 0usize));
    let answers = teams.script.calls::<calls::AnswerTeamRequest>();
    assert_eq!(answers[1][3].as_bool(), Some(false));
}

/// A leader removes a member once they confirm, and never themselves.
#[gpui_kit::test]
fn a_leader_removes_a_member_once_confirmed(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, true);
    teams.open_team(CLUB);
    assert!(
        !teams.shows(("teams-kick", 1usize)),
        "the leader themselves"
    );
    teams.click(("teams-kick", 0usize));
    assert_eq!(
        teams.script.count::<calls::KickTeamMember>(),
        0,
        "asked first"
    );
    teams.click("ok");
    let kicks = teams.script.calls::<calls::KickTeamMember>();
    assert_eq!(kicks.len(), 1);
    assert_eq!(kicks[0][2].as_str(), Some("Member01"));
    let members = teams.page.read_with(teams.app.cx(), |page, _| {
        page.view.team.as_ref().map(|team| team.nb_members)
    });
    assert_eq!(members, Some(24));
}

/// A leader writes to every member of the team at once, asked first.
#[gpui_kit::test]
fn a_leader_messages_every_member(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, true);
    teams.open_team(CLUB);
    teams.click("teams-message");
    // The field has the keys as the dialog opens.
    teams.type_text("Club Swiss tonight");
    teams.click("team-message-send");
    assert_eq!(teams.script.count::<calls::MessageTeam>(), 0, "asked first");
    teams.click("ok");
    let sent = teams.script.calls::<calls::MessageTeam>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][2].as_str(), Some("Club Swiss tonight"));
}

/// The page lists the account's teams and their leaders' messages.
#[gpui_kit::test]
fn the_accounts_teams_and_their_messages_are_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    assert_eq!(
        teams.label(("teams-mine", 0usize)).as_deref(),
        Some("KChess Club, 25 members")
    );
    assert!(
        teams.label(("teams-update", 0usize)).is_some_and(
            |label| label.starts_with("@leader") && label.ends_with("Club Swiss tonight")
        )
    );
    assert_eq!(
        teams.script.calls::<calls::TeamsOf>()[0][0].as_str(),
        Some(ACCOUNT)
    );
}

/// A team that cannot be read says why, with Try again, which reads it again.
#[gpui_kit::test]
fn a_team_that_fails_to_load_can_be_asked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams
        .script
        .fail::<calls::Team>("Lichess could not be reached.");
    teams.open_team(CLUB);
    assert!(teams.drawn(|window, _| { window.try_find_by_label("Try again").is_some() }));
    assert!(teams.shows("teams-team-retry"));
    teams.script.answer::<calls::Team>(club(false));
    teams.click("teams-team-retry");
    assert_eq!(teams.script.count::<calls::Team>(), 2);
    assert!(teams.shows("teams-leave"));
}

/// A write Lichess refuses because the account must connect again says so on the team, and
/// opening another team forgets it.
#[gpui_kit::test]
fn a_refused_write_asks_to_connect_again(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams
        .script
        .answer::<calls::LeaveTeam>(Reply::NeedsReconnect);
    teams.open_team(CLUB);
    teams.click("teams-leave");
    teams.click("ok");
    assert!(teams.shows("teams-reconnect"));
    // Still a member: nothing was left.
    assert!(teams.shows("teams-leave"));
    teams.open_team("open-rooks");
    assert!(!teams.shows("teams-reconnect"));
}

/// The messages of the account's teams, when Lichess needs the account to connect again, say
/// so in their place.
#[gpui_kit::test]
fn messages_that_need_a_new_login_ask_for_one(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    assert!(!teams.shows("teams-updates-reconnect"));
    teams
        .script
        .answer::<calls::TeamUpdates>(Reply::NeedsReconnect);
    teams
        .page
        .update(teams.app.cx(), |page, cx| page.load_account(cx));
    assert!(teams.shows("teams-updates-reconnect"));
    assert!(!teams.shows(("teams-update", 0usize)));
}
