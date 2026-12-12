use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::calls;
use kchess_contracts::types::{
    LichessTeam, Reply, TeamJoinRequest, TeamList, TeamMember, TeamUpdate, TeamUpdatePage,
    TournamentSummary,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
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

fn script_lichess(script: &Script, leader: bool) {
    script
        .on::<calls::SearchTeams>(|call| {
            let text = call.text.map(|text| text.into_string()).unwrap_or_default();
            let page = call.page.map_or(1, |page| page.get());
            Ok(if text == "quiet" || page == 2 {
                list(vec![team(QUIET, "Quiet Bishops", 2)], page as u32, 2)
            } else {
                list(vec![team(CLUB, "KChess Club", 25)], 1, 2)
            })
        })
        .answer::<calls::TeamsOf>(vec![club(leader)])
        .answer::<calls::TeamUpdates>(Reply::Done(messages()))
        .on::<calls::Team>(move |call| {
            Ok(match call.id.as_str() {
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

struct Teams(PageWindow<TeamsPage>);

impl std::ops::Deref for Teams {
    type Target = PageWindow<TeamsPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Teams {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn open(cx: &mut gpui_kit::TestAppContext, account: bool, leader: bool) -> Teams {
    let (mut app, script) = Started::scripted(cx);
    script_lichess(&script, leader);
    app.cx().run_until_parked();
    if account {
        app.with_window(|_, cx| {
            let settings = kchess_contracts::defaults::default_settings().core();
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
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.));
    let mut teams = Teams(PageWindow::open(app, script, size, TeamsPage::new));
    teams.on_page(|page, _, cx| page.shown(cx));
    teams
}

impl Teams {
    fn open_team(&mut self, id: &str) {
        self.on_page(|page, _, cx| page.show_team(id, cx));
    }
}

#[gpui_kit::test]
fn join_enters_an_open_team(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team("open-rooks");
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
    let members = teams.read(|page| page.view.team.as_ref().map(|team| team.nb_members));
    assert_eq!(members, Some(24));
}

#[gpui_kit::test]
fn a_team_of_thousands_draws_one_page_of_members(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.script.answer::<calls::TeamMembers>(
        (0..5_000)
            .map(|n| TeamMember {
                name: format!("member{n:04}"),
                title: None,
                joined_at: Some(0),
            })
            .collect::<Vec<_>>(),
    );
    teams.open_team(CLUB);
    let drawn = |teams: &mut Teams| {
        teams.drawn(|window, _| {
            (0..100usize)
                .filter(|row| window.try_find(("teams-member", *row)).is_some())
                .count()
        })
    };
    assert_eq!(drawn(&mut teams), super::team::MEMBERS_PAGE);
    teams.on_page(|page, _, cx| {
        page.view.members_page = 249;
        cx.notify();
    });
    assert_eq!(drawn(&mut teams), super::team::MEMBERS_PAGE);
    assert_eq!(
        teams.label(("teams-member-name", 0usize)).as_deref(),
        Some("@member4980")
    );
}

#[gpui_kit::test]
fn forward_returns_to_the_team_left_with_back(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let mut teams = open(cx, true, false);
    teams.open_team(CLUB);
    teams.on_page(|page, window, cx| {
        page.step(-1, window, cx);
        assert!(page.view.id.is_none());
        assert!(page.can_step(1, cx));
        page.step(1, window, cx);
        assert_eq!(page.view.id.as_deref(), Some(CLUB));
        assert!(!page.can_step(1, cx));
    });
}
