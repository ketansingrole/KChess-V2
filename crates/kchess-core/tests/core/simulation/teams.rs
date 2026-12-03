//! Team pages and team messages: Bob, connected with Alice, joins an open team (with its
//! password when it has one) and asks to join Alice's, which she reviews: she lets him in or turns
//! him down, and now and then removes him once in. Alice messages her team once or twice, and Bob
//! leaves the open team now and then. Each acts again after a failure, as a person does, until
//! KChess says it is done or Lichess turned it down.
//!
//! After every seed: Lichess holds what each meant, and what KChess told them: a message sent is
//! there once, and one KChess said failed is not; an answer to a request KChess called refused
//! was never given. Then every page reads as Lichess has it: each team as Bob sees it, its
//! members, Alice's pending requests, Bob's teams, the team's events, and every message, page by
//! page, the newest first.

use kchess_contracts::ErrorKind;
use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use std::time::Duration;

use super::{open, paused, tracing};
use crate::lichess_sim::SimLichess;
use crate::lichess_sim::teams::{Request, Team, Teams};
use crate::signed_in::Profile;

/// How many attempts at one action a person makes before the run counts as stuck.
const TRIES: usize = 200;
const CLUB: &str = "kc-club";
const OPEN: &str = "open-club";

/// What a person did and was told, for the failure's message.
#[derive(Debug, Default)]
struct Run {
    steps: Vec<String>,
}

/// A wait between attempts, as a person takes.
async fn pause(rng: &mut Rng) {
    tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
}

/// `method` with `args`, again after a failure until it answers `true`; `Err` with the refusal
/// when Lichess turns it down, which a person takes as their answer.
async fn act(
    profile: &Profile,
    rng: &mut Rng,
    run: &mut Run,
    method: &str,
    args: Vec<Value>,
) -> Result<(), String> {
    for _ in 0..TRIES {
        let answer = profile.core.call(method, args.clone()).await;
        run.steps.push(format!("{method} {args:?}: {answer:?}"));
        match answer {
            Ok(Value::Bool(true)) => return Ok(()),
            Err(cause) if cause.kind == Some(ErrorKind::Refused) => return Err(cause.message),
            _ => pause(rng).await,
        }
    }
    panic!("{method} never answered: {run:?}");
}

/// `method` with `args`, read again after a failure until it answers.
async fn read(
    profile: &Profile,
    rng: &mut Rng,
    run: &Run,
    method: &str,
    args: Vec<Value>,
) -> Value {
    let mut failures = Vec::new();
    for _ in 0..TRIES {
        match profile.core.call(method, args.clone()).await {
            Ok(answer) => return answer,
            Err(cause) => failures.push(cause.message),
        }
        pause(rng).await;
    }
    panic!("{method} {args:?} never read: {failures:?}, {run:?}");
}

/// An arena of `team`'s as lila's `ApiJsonView` lists it, starting at `starts`.
fn arena(id: &str, starts: i64) -> Value {
    json!({
        "id": id, "createdBy": "alice", "system": "arena", "minutes": 60,
        "clock": { "limit": 300, "increment": 0 }, "rated": true, "fullName": format!("{id} Arena"),
        "nbPlayers": 4, "variant": { "key": "standard", "short": "Std", "name": "Standard" },
        "startsAt": starts, "finishesAt": starts + 3_600_000, "status": 10,
        "perf": { "key": "blitz", "name": "Blitz", "position": 1 }, "teamMember": CLUB,
    })
}

/// A Swiss event of the team as lila's `SwissJson.api` lists it.
fn swiss(id: &str, starts: i64) -> Value {
    json!({
        "id": id, "createdBy": "alice", "startsAt": kchess_domain::calendar::iso_millis(starts).expect("a time"),
        "name": format!("{id} Swiss"), "clock": { "limit": 600, "increment": 5 },
        "variant": "standard", "round": 0, "nbRounds": 7, "nbPlayers": 3, "nbOngoing": 0,
        "status": "created", "verdicts": { "list": [], "accepted": true }, "rated": true,
    })
}

/// The two teams: Alice's, whose leaders review who joins, and an open one, maybe with a
/// password; each with a few members and maybe its members hidden from others.
fn teams(rng: &mut Rng, now: i64) -> Vec<Team> {
    let members = |rng: &mut Rng, leader: &str, tag: &str| -> Vec<(String, i64)> {
        let mut members = vec![(leader.to_string(), now - 90 * 86_400_000)];
        for n in 0..rng.below(5) {
            members.push((
                format!("{tag}{n}"),
                now - rng.below(80) as i64 * 86_400_000 - n as i64,
            ));
        }
        members
    };
    let events = |rng: &mut Rng, make: fn(&str, i64) -> Value, tag: &str| -> Vec<Value> {
        (0..rng.below(4))
            .map(|n| {
                make(
                    &format!("{tag}{n:07}"),
                    now + rng.below(30) as i64 * 86_400_000,
                )
            })
            .collect()
    };
    vec![
        Team {
            id: CLUB.into(),
            name: "KChess Club".into(),
            open: false,
            password: None,
            leaders: vec!["Alice".into()],
            members: members(rng, "Alice", "Member"),
            requests: Vec::new(),
            public_members: rng.chance(50),
            arenas: events(rng, arena, "A"),
            swiss: events(rng, swiss, "S"),
            accepts_after: None,
        },
        Team {
            id: OPEN.into(),
            name: "Open Club".into(),
            open: true,
            password: rng.chance(40).then(|| "knight".to_string()),
            leaders: vec!["Carol".into()],
            members: members(rng, "Carol", "Player"),
            requests: Vec::new(),
            public_members: rng.chance(50),
            arenas: Vec::new(),
            swiss: Vec::new(),
            accepts_after: None,
        },
    ]
}

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let sim = SimLichess::new(seed);
        let now = sim.wall_ms();
        let sim = sim.with_teams(teams(rng, now));
        let profile = open(&sim);
        profile.connect("Bob", "lip_bob");
        let mut run = Run::default();
        let password = sim
            .teams()
            .team(OPEN)
            .and_then(|team| team.password.clone());
        // Bob joins the open team, and asks to join Alice's.
        let joined = act(
            &profile,
            rng,
            &mut run,
            "joinTeam",
            vec![json!("Bob"), json!(OPEN), Value::Null, json!(password)],
        )
        .await;
        assert_eq!(joined, Ok(()), "the open team turned Bob away: {run:?}");
        let asked = act(
            &profile,
            rng,
            &mut run,
            "joinTeam",
            vec![
                json!("Bob"),
                json!(CLUB),
                json!("Hello, I play at the club on Tuesdays and would like to join."),
                Value::Null,
            ],
        )
        .await;
        assert_eq!(
            asked,
            Ok(()),
            "Alice's team turned Bob's request away: {run:?}"
        );
        let context = |run: &Run| {
            format!(
                "faults {:?}, teams {:?}, {run:?}",
                sim.faults(),
                sim.teams()
            )
        };
        // Alice finds his request among hers, and answers it.
        let pending = read(
            &profile,
            rng,
            &run,
            "teamRequests",
            vec![json!("Alice"), json!(CLUB)],
        )
        .await;
        let names: Vec<&str> = pending
            .as_array()
            .map(|pending| {
                pending
                    .iter()
                    .filter_map(|request| request["name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            names,
            vec!["Bob"],
            "Alice's requests: {pending}, {}",
            context(&run)
        );
        let accept = rng.chance(60);
        let answered = act(
            &profile,
            rng,
            &mut run,
            "answerTeamRequest",
            vec![json!("Alice"), json!(CLUB), json!("Bob"), json!(accept)],
        )
        .await;
        let club = || sim.teams().team(CLUB).cloned().expect("Alice's team");
        // An answer KChess called refused was never given; one it called done was.
        let given = !club().pending("Bob");
        assert_eq!(answered.is_ok(), given, "Bob's request: {}", context(&run));
        assert_eq!(
            club().is_member("Bob"),
            accept && given,
            "{}",
            context(&run)
        );
        if accept && rng.chance(30) {
            let kicked = act(
                &profile,
                rng,
                &mut run,
                "kickTeamMember",
                vec![json!("Alice"), json!(CLUB), json!("Bob")],
            )
            .await;
            assert_eq!(kicked, Ok(()), "{}", context(&run));
            assert!(!club().is_member("Bob"), "{}", context(&run));
        }
        // Alice messages her team, once or twice.
        let mut meant: Vec<(String, bool)> = Vec::new();
        for n in 0..1 + rng.below(2) {
            let text = format!("Club night {n}: seed {seed}");
            let sent = act(
                &profile,
                rng,
                &mut run,
                "messageTeam",
                vec![json!("Alice"), json!(CLUB), json!(text)],
            )
            .await;
            meant.push((text, sent.is_ok()));
            tokio::time::sleep(Duration::from_secs(rng.below(120) as u64)).await;
        }
        for (text, sent) in &meant {
            let copies = sim
                .teams()
                .updates
                .iter()
                .filter(|update| &update.text == text)
                .count();
            assert_eq!(
                copies,
                usize::from(*sent),
                "{text:?} KChess called {}: {}",
                if *sent { "sent" } else { "failed" },
                context(&run)
            );
        }
        if rng.chance(40) {
            let left = act(
                &profile,
                rng,
                &mut run,
                "leaveTeam",
                vec![json!("Bob"), json!(OPEN)],
            )
            .await;
            assert_eq!(left, Ok(()), "{}", context(&run));
        }
        let teams = sim.teams();
        assert_eq!(
            teams.team(OPEN).is_some_and(|team| team.is_member("Bob")),
            !run.steps
                .iter()
                .any(|step| step.starts_with("leaveTeam") && step.ends_with("Ok(Bool(true))")),
            "{}",
            context(&run)
        );
        check_pages(&profile, rng, &teams, &run, &context(&run)).await;
        if tracing() {
            eprintln!(
                "{} requests, unanswered {:?}, {}",
                sim.seen().len(),
                sim.unknown(),
                context(&run)
            );
        }
        profile.core.close().await;
    });
}

/// Every page reads as Lichess has it.
async fn check_pages(profile: &Profile, rng: &mut Rng, teams: &Teams, run: &Run, context: &str) {
    for id in [CLUB, OPEN] {
        let team = teams.team(id).expect("the team");
        // The team as Bob sees it.
        let read_team = read(profile, rng, run, "team", vec![json!(id), json!("Bob")]).await;
        let requested =
            !team.is_member("Bob") && team.requests.iter().any(|r: &Request| r.user == "Bob");
        assert_eq!(
            read_team["joined"],
            json!(team.is_member("Bob")),
            "{id}: {read_team}, {context}"
        );
        assert_eq!(
            read_team["requested"],
            json!(requested),
            "{id}: {read_team}, {context}"
        );
        assert_eq!(
            read_team["nbMembers"],
            json!(team.members.len()),
            "{id}: {read_team}, {context}"
        );
        assert_eq!(read_team["leaders"], json!(team.leaders), "{id}: {context}");
        // Its members, the latest to join first, as a member sees them.
        let viewer = if team.is_member("Bob") {
            "Bob"
        } else {
            "Alice"
        };
        if team.public_members || team.is_member(viewer) {
            let members = read(
                profile,
                rng,
                run,
                "teamMembers",
                vec![json!(id), json!(viewer)],
            )
            .await;
            let mut want = team.members.clone();
            want.sort_by_key(|member| std::cmp::Reverse(member.1));
            let want: Vec<Value> = want
                .into_iter()
                .map(|(name, at)| json!({ "name": name, "joinedAt": at }))
                .collect();
            assert_eq!(
                members,
                json!(want),
                "{id}'s members as {viewer}: {context}"
            );
        }
    }
    let club = teams.team(CLUB).expect("Alice's team");
    // Alice's pending requests.
    let pending = read(
        profile,
        rng,
        run,
        "teamRequests",
        vec![json!("Alice"), json!(CLUB)],
    )
    .await;
    let want: Vec<Value> = club
        .requests
        .iter()
        .filter(|request| !request.declined)
        .map(|request| json!({ "name": request.user, "message": request.message, "date": request.date }))
        .collect();
    assert_eq!(pending, json!(want), "Alice's requests: {context}");
    // Bob's teams.
    let of = read(profile, rng, run, "teamsOf", vec![json!("Bob")]).await;
    let ids: Vec<&str> = of
        .as_array()
        .map(|teams| {
            teams
                .iter()
                .filter_map(|team| team["id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let want: Vec<&str> = teams
        .teams
        .iter()
        .filter(|team| team.is_member("Bob"))
        .map(|team| team.id.as_str())
        .collect();
    assert_eq!(ids, want, "Bob's teams: {of}, {context}");
    // The team's events, the latest to start first.
    let events = read(profile, rng, run, "teamTournaments", vec![json!(CLUB)]).await;
    let mut want: Vec<(i64, String)> = club
        .arenas
        .iter()
        .map(|arena| {
            (
                arena["startsAt"].as_i64().expect("a start"),
                arena["id"].as_str().expect("an id").to_string(),
            )
        })
        .chain(club.swiss.iter().map(|swiss| {
            let starts = swiss["startsAt"].as_str().expect("a start");
            let at = kchess_domain::calendar::parse_iso_millis(starts).expect("an ISO time");
            (at, swiss["id"].as_str().expect("an id").to_string())
        }))
        .collect();
    want.sort_by_key(|event| std::cmp::Reverse(event.0));
    let read_events: Vec<(i64, String)> = events
        .as_array()
        .map(|events| {
            events
                .iter()
                .map(|event| {
                    (
                        event["startsAt"].as_i64().unwrap_or(-1),
                        event["id"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(read_events, want, "the team's events: {events}, {context}");
    // Every message to Alice's teams, page by page, the newest first.
    let mut want: Vec<&crate::lichess_sim::teams::Update> = teams.updates.iter().collect();
    want.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.id.cmp(&a.id)));
    let want: Vec<Value> = want
        .into_iter()
        .map(|update| json!({ "id": update.id, "sender": update.sender, "text": update.text }))
        .collect();
    let mut got = Vec::new();
    let mut page = 1;
    loop {
        let read_page = read(
            profile,
            rng,
            run,
            "teamUpdates",
            vec![json!("Alice"), json!(CLUB), json!(page)],
        )
        .await;
        for update in read_page["updates"].as_array().cloned().unwrap_or_default() {
            got.push(
                json!({ "id": update["id"], "sender": update["sender"], "text": update["text"] }),
            );
        }
        if read_page["page"].as_u64().unwrap_or(0) >= read_page["pages"].as_u64().unwrap_or(0) {
            break;
        }
        page += 1;
    }
    assert_eq!(got, want, "the team's messages: {context}");
}

/// Each fix fails within the first hundred seeds when taken out: 0 finds an accepted request
/// called refused, the accept's answer lost and sent again (`answer_team_request` settles it),
/// and 2 a message called failed though it was sent, sent again after its answer was lost and
/// refused as a duplicate (`message_team` settles it).
#[test]
fn random_team_pages_hold_what_each_meant() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
