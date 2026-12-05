//! Teams over local fixtures: a player's teams, finding teams (a search and the most popular),
//! one team as the account, its events and members, joining and leaving, the messages from the
//! account's teams, the leaders' tools, and the reconnect answer of every call made as the
//! account.

use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, capabilities_for, form_fields, http_client,
    ndjson, serve,
};
use kchess_contracts::types::UsageKind;
use kchess_core_lichess::host::Host;
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore, Reply as Outcome};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::teams::{
    answer_team_request, join_team, kick_team_member, leave_team, message_team, search_teams, team,
    team_members, team_requests, team_tournaments, team_updates, teams_of,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// A write as Lichess saw it: method, path and form fields.
type Sent = (String, String, Vec<(String, String)>);

fn lichess(base: &str, host: &Arc<Recording>, tokens: Arc<MemoryTokens>) -> Lichess {
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_lichess::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, policy);
    Lichess::new(
        client,
        capabilities_for(host),
        MemoryStore::with_accounts(&[]) as Arc<dyn LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    )
}

/// A team as Lichess sends it (`Team.yaml`).
fn club() -> Value {
    json!({
        "id": "club",
        "name": "The Club",
        "description": "Thursday blitz and a monthly Swiss.",
        "open": false,
        "leader": { "name": "Founder", "id": "founder" },
        "leaders": [
            { "name": "Alice", "id": "alice", "patron": true },
            { "name": "Founder", "id": "founder" },
        ],
        "nbMembers": 42,
        "flair": "activity.trophy",
        "joined": true,
        "requested": false,
    })
}

fn paginator(results: Value, page: u32, pages: u32, total: u64) -> String {
    json!({
        "currentPage": page,
        "maxPerPage": 15,
        "currentPageResults": results,
        "previousPage": null,
        "nextPage": null,
        "nbResults": total,
        "nbPages": pages,
    })
    .to_string()
}

/// A player's teams are read with their own login, each with its leaders; an entry that is not a
/// team is left out.
#[tokio::test]
async fn reads_a_players_teams_with_their_login() {
    let fixture = serve(|seen| match seen.path() {
        "/api/team/of/Alice" => Reply::Json(200, json!([club(), { "name": "no id" }]).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let teams = teams_of(&lichess, "Alice", UsageKind::Profile)
        .await
        .unwrap();
    crate::support::wire::assert_wire("teamsOf", &teams);
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].leaders, ["Alice", "Founder"]);
    assert_eq!(teams[0].nb_members, 42);
    let asked = &fixture.to("/api/team/of/Alice")[0];
    assert_eq!(asked.header("Authorization"), Some("Bearer Alice-token"));
}

/// An empty search lists the most popular teams; text searches for it. Both ask for the page.
#[tokio::test]
async fn finds_teams_by_name_or_lists_the_most_popular() {
    let fixture = serve(|seen| match seen.path() {
        "/api/team/all" => Reply::Json(200, paginator(json!([club()]), 2, 9, 130)),
        "/api/team/search" => Reply::Json(
            200,
            paginator(
                json!([{ "id": "coders", "name": "Coders" }, { "id": 3 }]),
                1,
                1,
                1,
            ),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(&fixture.base, &host, Arc::new(MemoryTokens::default()));
    let popular = search_teams(&lichess, "", 2).await.unwrap();
    crate::support::wire::assert_wire("searchTeams.popular", &popular);
    assert_eq!((popular.page, popular.pages, popular.total), (2, 9, 130));
    // Asked anonymously, a team does not say whether the account is in it.
    assert_eq!(popular.teams[0].joined, None);
    let asked = &fixture.to("/api/team/all")[0];
    assert_eq!(asked.query("page").as_deref(), Some("2"));
    assert_eq!(asked.header("Authorization"), None);

    let found = search_teams(&lichess, "chess coders", 1).await.unwrap();
    let ids: Vec<&str> = found.teams.iter().map(|team| team.id.as_str()).collect();
    assert_eq!(ids, ["coders"]);
    let asked = &fixture.to("/api/team/search")[0];
    assert_eq!(asked.query("text").as_deref(), Some("chess+coders"));
    assert_eq!(asked.query("page").as_deref(), Some("1"));
}

/// A team asked as an account with a login says whether it is a member; without one it does
/// not.
#[tokio::test]
async fn reads_a_team_as_the_account_and_anonymously() {
    let fixture = serve(|seen| match seen.path() {
        "/api/team/club" => Reply::Json(200, club().to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let signed = team(&lichess, "club", "Alice").await.unwrap();
    crate::support::wire::assert_wire("team", &signed);
    assert_eq!((signed.joined, signed.requested), (Some(true), Some(false)));
    assert!(!signed.open);
    assert_eq!(
        signed.description.as_deref(),
        Some("Thursday blitz and a monthly Swiss.")
    );
    let anonymous = team(&lichess, "club", "").await.unwrap();
    assert_eq!((anonymous.joined, anonymous.requested), (None, None));
    let asked = fixture.to("/api/team/club");
    assert_eq!(asked[0].header("Authorization"), Some("Bearer Alice-token"));
    assert_eq!(asked[1].header("Authorization"), None);
}

/// A team's events are its arenas and Swiss events together, the latest to start first.
#[tokio::test]
async fn lists_a_teams_arenas_and_swiss_events_latest_first() {
    let arena = json!({
        "id": "Arena123", "fullName": "Club Arena", "status": 30,
        "variant": { "key": "standard", "name": "Standard" }, "rated": true,
        "clock": { "limit": 600, "increment": 0 }, "minutes": 60, "nbPlayers": 8,
        "startsAt": 1_791_259_200_000i64,
    });
    let swiss = json!({
        "id": "Swiss123", "name": "Club Swiss", "status": "created",
        "variant": "standard", "rated": true, "clock": { "limit": 600, "increment": 5 },
        "nbPlayers": 3, "nbRounds": 7, "round": 0, "startsAt": "2026-10-31T18:00:00Z",
    });
    let fixture = serve(move |seen| match seen.path() {
        "/api/team/club/arena" => Reply::Text(
            200,
            "application/x-ndjson",
            ndjson(std::slice::from_ref(&arena)),
        ),
        "/api/team/club/swiss" => Reply::Text(
            200,
            "application/x-ndjson",
            ndjson(std::slice::from_ref(&swiss)),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(&fixture.base, &host, Arc::new(MemoryTokens::default()));
    let events = team_tournaments(&lichess, "club").await.unwrap();
    let ids: Vec<&str> = events.iter().map(|event| event.id.as_str()).collect();
    assert_eq!(ids, ["Swiss123", "Arena123"]);
    for path in ["/api/team/club/arena", "/api/team/club/swiss"] {
        assert_eq!(fixture.to(path)[0].query("max").as_deref(), Some("10"));
    }
}

/// A team's members are read from its stream with the account's login (a private team lists
/// them only to its members), each with their title and when they joined.
#[tokio::test]
async fn reads_a_teams_members_as_the_account() {
    let fixture = serve(|seen| match seen.path() {
        "/api/team/club/users" => Reply::Text(
            200,
            "application/x-ndjson",
            ndjson(&[
                json!({ "id": "yulia", "name": "Yulia", "title": "NM", "joinedTeamAt": 1_792_241_704_904i64 }),
                json!({ "id": "bob", "name": "Bob" }),
                json!({ "id": "unnamed" }),
            ]),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let members = team_members(&lichess, "club", "Alice").await.unwrap();
    crate::support::wire::assert_wire("teamMembers", &members);
    let names: Vec<&str> = members.iter().map(|member| member.name.as_str()).collect();
    assert_eq!(names, ["Yulia", "Bob"]);
    assert_eq!(members[0].title.as_deref(), Some("NM"));
    assert_eq!(members[0].joined_at, Some(1_792_241_704_904));
    let asked = &fixture.to("/api/team/club/users")[0];
    assert_eq!(asked.header("Authorization"), Some("Bearer Alice-token"));
}

/// Joining sends the message and password only when given; leaving posts to quit. Each is sent
/// once, as the account.
#[tokio::test]
async fn joins_with_a_message_and_password_and_leaves_as_the_account() {
    let fixture = serve(|_| Reply::Json(200, json!({ "ok": true }).to_string())).await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let message = "I play every Thursday and would like to join.";
    let joined = join_team(&lichess, "Alice", "club", Some(message), Some("knight"))
        .await
        .unwrap();
    assert_eq!(joined, Outcome::Done(true));
    let joined = join_team(&lichess, "Alice", "open-club", None, None)
        .await
        .unwrap();
    assert_eq!(joined, Outcome::Done(true));
    let left = leave_team(&lichess, "Alice", "club").await.unwrap();
    assert_eq!(left, Outcome::Done(true));
    let sent: Vec<Sent> = fixture
        .requests()
        .iter()
        .map(|seen| {
            assert_eq!(seen.header("Authorization"), Some("Bearer Alice-token"));
            (
                seen.method.clone(),
                seen.target.clone(),
                form_fields(&seen.body),
            )
        })
        .collect();
    let pairs = |fields: &[(&str, &str)]| -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    assert_eq!(
        sent,
        [
            (
                "POST".to_string(),
                "/team/club/join".to_string(),
                pairs(&[("message", message), ("password", "knight")])
            ),
            (
                "POST".to_string(),
                "/team/open-club/join".to_string(),
                Vec::new()
            ),
            (
                "POST".to_string(),
                "/team/club/quit".to_string(),
                Vec::new()
            ),
        ]
    );
}

fn update(id: &str, team: &str, text: &str) -> Value {
    json!({
        "msg": {
            "id": id,
            "team": { "id": team, "name": "The Club" },
            "text": text,
            "sender": { "name": "Founder", "id": "founder" },
            "date": 1_793_024_034_576i64,
        },
        "seen": false,
    })
}

/// The messages from the account's teams, and one team's, each page as asked.
#[tokio::test]
async fn reads_the_messages_from_the_accounts_teams_and_from_one_team() {
    let fixture = serve(|seen| {
        let updates = |results: Value| {
            json!({
                "updates": serde_json::from_str::<Value>(&paginator(results, 2, 3, 13)).unwrap(),
                "byTeam": [],
            })
        };
        match seen.path() {
            "/team/updates" => Reply::Json(
                200,
                updates(json!([
                    update("AAAAAAAt", "club", "Swiss on Thursday."),
                    { "msg": { "id": "broken" }, "seen": true },
                ]))
                .to_string(),
            ),
            "/team/updates/club" => {
                let mut answer = updates(json!([update("AAAAAACq", "club", "Welcome!")]));
                answer["team"] = json!({ "id": "club", "name": "The Club" });
                answer["subscribed"] = json!(true);
                Reply::Json(200, answer.to_string())
            }
            _ => Reply::Json(404, "{}".into()),
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let Outcome::Done(all) = team_updates(&lichess, "Alice", None, 2).await.unwrap() else {
        panic!("the messages were read");
    };
    crate::support::wire::assert_wire("teamUpdates", &all);
    assert_eq!((all.page, all.pages), (2, 3));
    assert_eq!(all.updates.len(), 1);
    assert_eq!(all.updates[0].sender, "Founder");
    assert_eq!(
        all.updates[0].team.as_ref().map(|team| team.id.as_str()),
        Some("club")
    );
    let Outcome::Done(one) = team_updates(&lichess, "Alice", Some("club"), 1)
        .await
        .unwrap()
    else {
        panic!("the team's messages were read");
    };
    assert_eq!(one.updates[0].text, "Welcome!");
    let asked = &fixture.to("/team/updates")[0];
    assert_eq!(asked.query("page").as_deref(), Some("2"));
    assert_eq!(asked.header("Authorization"), Some("Bearer Alice-token"));
    let asked = &fixture.to("/team/updates/club")[0];
    assert_eq!(asked.query("page").as_deref(), Some("1"));
}

/// A leader reads the join requests, accepts one, declines another, removes a member and sends
/// every member a message: each once, as the account, to its own address.
#[tokio::test]
async fn a_leader_answers_requests_removes_a_member_and_messages_the_team() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/team/club/requests") => Reply::Json(
            200,
            json!([
                {
                    "request": { "userId": "mohammed", "teamId": "club", "date": 1_793_058_163_819i64,
                                 "message": "I would like to join your team, please let me in!" },
                    "user": { "id": "mohammed", "username": "Mohammed", "perfs": {} },
                },
                { "request": { "userId": "yulia", "teamId": "club", "date": 1_793_058_163_843i64 },
                  "user": { "id": "yulia" } },
                { "request": { "teamId": "club" }, "user": {} },
            ])
            .to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let Outcome::Done(requests) = team_requests(&lichess, "Alice", "club").await.unwrap() else {
        panic!("the requests were read");
    };
    crate::support::wire::assert_wire("teamRequests", &requests);
    let names: Vec<&str> = requests
        .iter()
        .map(|request| request.name.as_str())
        .collect();
    // A user without a name is named by their id; a request without a user id is left out.
    assert_eq!(names, ["Mohammed", "yulia"]);
    assert_eq!(requests[1].message, None);
    let outcomes = [
        answer_team_request(&lichess, "Alice", "club", "Mohammed", true)
            .await
            .unwrap(),
        answer_team_request(&lichess, "Alice", "club", "yulia", false)
            .await
            .unwrap(),
        kick_team_member(&lichess, "Alice", "club", "Bob")
            .await
            .unwrap(),
        message_team(&lichess, "Alice", "club", "Swiss at 8 tonight.")
            .await
            .unwrap(),
    ];
    assert!(outcomes.iter().all(|done| *done == Outcome::Done(true)));
    let posted: Vec<(String, String)> = fixture
        .requests()
        .iter()
        .filter(|seen| seen.method == "POST")
        .map(|seen| {
            assert_eq!(seen.header("Authorization"), Some("Bearer Alice-token"));
            (seen.target.clone(), seen.body.clone())
        })
        .collect();
    assert_eq!(
        posted,
        [
            (
                "/api/team/club/request/Mohammed/accept".to_string(),
                String::new()
            ),
            (
                "/api/team/club/request/yulia/decline".to_string(),
                String::new()
            ),
            ("/api/team/club/kick/Bob".to_string(), String::new()),
            (
                "/team/club/pm-all".to_string(),
                "message=Swiss+at+8+tonight.".to_string()
            ),
        ]
    );
}

/// Every call made as the account asks to reconnect when Lichess refuses its login or it lacks
/// the team permission, and without a login it sends nothing.
#[tokio::test]
async fn every_account_call_asks_to_reconnect_without_the_permission() {
    for status in [401, 403] {
        let fixture =
            serve(move |_| Reply::Json(status, json!({ "error": "Missing scope" }).to_string()))
                .await;
        let host = Arc::new(Recording::default());
        let lichess = lichess(
            &fixture.base,
            &host,
            MemoryTokens::with(&[("Alice", "Alice-token")]),
        );
        let reconnects = [
            join_team(&lichess, "Alice", "club", None, None)
                .await
                .unwrap()
                == Outcome::NeedsReconnect,
            leave_team(&lichess, "Alice", "club").await.unwrap() == Outcome::NeedsReconnect,
            matches!(
                team_updates(&lichess, "Alice", None, 1).await,
                Ok(Outcome::NeedsReconnect)
            ),
            matches!(
                team_requests(&lichess, "Alice", "club").await,
                Ok(Outcome::NeedsReconnect)
            ),
            answer_team_request(&lichess, "Alice", "club", "Bob", true)
                .await
                .unwrap()
                == Outcome::NeedsReconnect,
            kick_team_member(&lichess, "Alice", "club", "Bob")
                .await
                .unwrap()
                == Outcome::NeedsReconnect,
            message_team(&lichess, "Alice", "club", "Hi").await.unwrap() == Outcome::NeedsReconnect,
        ];
        assert_eq!(reconnects, [true; 7], "status {status}");
    }
    let fixture = serve(|_| Reply::Json(200, json!({ "ok": true }).to_string())).await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(&fixture.base, &host, Arc::new(MemoryTokens::default()));
    assert_eq!(
        leave_team(&lichess, "Alice", "club").await.unwrap(),
        Outcome::NeedsReconnect
    );
    assert!(fixture.requests().is_empty());
}
