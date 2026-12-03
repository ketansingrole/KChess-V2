//! A tournament, start to finish, an arena (a team battle, or one for a team's members, now and
//! then) or a Swiss event: the player joins it, plays each game Lichess pairs them into, and
//! between games now and then pauses (withdraws) and comes back. An arena pairs Alice a moment
//! after each game ends, so the next game's start can reach KChess while the last one is still
//! ending on the board; a Swiss event pairs her once a round, each round a while after the last
//! one's game ended, and a round she is out of goes on without her. A Swiss event is its team's,
//! and an arena may be for a team's members: outside the team, she joins it first.
//! The app keeps Alice's event stream open as it does: for challenges when they are wanted, and
//! otherwise only because she joined.
//!
//! After every seed: every game the event paired reached the board on its own and was played to
//! its end, each checked as `live` checks a game; a join or a pause that succeeded is what the
//! core keeps of Alice's place; the finished event is forgotten once looked up; and help came
//! back, looked up or not. In an arena, help was never lent from a join that succeeded until a
//! pause that did either, as Lichess may pair her any moment and its stream can take a minute to
//! say so. A team battle's standings read as Lichess ranks its teams (rank, score and leaders),
//! and a Swiss event's as it ranks its players (rank, points, rating and title).

use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{assert_help_returns, board, check_live, open, paused, play_live, settles, tracing};
use crate::lichess_sim::teams::Team;
use crate::lichess_sim::{SimLichess, SwissPlayer, battle_title};
use crate::signed_in::Profile;

/// Which tournament a run plays.
#[derive(Clone, Copy, Debug, PartialEq)]
enum System {
    Arena,
    Swiss,
    /// An arena between teams: Alice joins with one of hers.
    TeamBattle,
    /// An arena only a team's members join.
    TeamArena,
}

impl System {
    /// Its name in the core's calls.
    fn name(self) -> &'static str {
        match self {
            System::Arena | System::TeamBattle | System::TeamArena => "arena",
            System::Swiss => "swiss",
        }
    }

    fn id(self) -> &'static str {
        match self {
            System::Arena => "Arena123",
            System::Swiss => "Swiss123",
            System::TeamBattle => "Battle12",
            System::TeamArena => "TeamAren",
        }
    }

    /// Whether it pairs as an arena does.
    fn arena(self) -> bool {
        self != System::Swiss
    }
}

/// How long the arena pairs, on the paused clock, from Alice's first join.
const LENGTH: Duration = Duration::from_secs(4 * 60);
/// The Swiss event's rounds, and the rest before each.
const ROUNDS: usize = 5;
/// The team a Swiss event belongs to, or a team arena takes players from.
const EVENT_TEAM: &str = "club";
const INTERVAL: Duration = Duration::from_secs(20);
/// The Scholar's mate: seven plies, white mates.
const SCHOLAR: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
/// The longest the event may take, on the paused clock, past its length.
const OVERTIME: Duration = Duration::from_secs(30 * 60);

/// What the player did in one seed, printed when a check fails.
#[derive(Debug)]
struct Run {
    system: System,
    steps: Vec<String>,
}

/// Whether the core keeps Alice's place in the event.
async fn kept(profile: &Profile, system: System) -> Option<bool> {
    let joined = profile.core.call("joinedTournaments", vec![]).await.ok()?;
    Some(
        joined
            .as_array()?
            .iter()
            .any(|entry| entry["id"] == json!(system.id())),
    )
}

/// The team Alice joins a team battle with, as its page offers them: the battle's teams she is
/// in, which the page reads from Lichess (one of them, when she has several).
async fn battle_team(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> String {
    let system = run.system;
    let battle = sim.battle().expect("a battle");
    let mut failures = Vec::new();
    loop {
        assert!(
            failures.len() < 100,
            "the battle never read: {:?}, faults {:?}",
            failures.iter().rev().take(3).collect::<Vec<_>>(),
            sim.faults()
        );
        let args = vec![
            json!(system.name()),
            json!(system.id()),
            json!("Alice"),
            json!(1),
        ];
        let detail = profile.core.call("tournament", args).await;
        if let Ok(detail) = &detail {
            let read = &detail["teamBattle"];
            let names: Vec<(Value, Value)> = read["teams"]
                .as_array()
                .map(|teams| {
                    teams
                        .iter()
                        .map(|team| (team["id"].clone(), team["name"].clone()))
                        .collect()
                })
                .unwrap_or_default();
            let sent: Vec<(Value, Value)> = battle
                .teams
                .iter()
                .map(|(id, name, _)| (json!(id), json!(name)))
                .collect();
            assert_eq!(
                names,
                sent,
                "the battle's teams read as {read}: {run:?}, faults {:?}",
                sim.faults()
            );
            let with: Vec<String> = read["joinWith"]
                .as_array()
                .map(|teams| {
                    teams
                        .iter()
                        .filter_map(|team| team.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(with, battle.alices, "the teams to join with: {read}");
            let team = with[rng.below(with.len())].clone();
            run.step(format!("join with {team}"));
            return team;
        }
        failures.push(detail);
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

/// Joins the event, again after a failure as a person would, until it succeeds (true) or the
/// event is over. Lichess never refuses a join Alice may make.
async fn join(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    let system = run.system;
    let team = if system == System::TeamBattle {
        Some(battle_team(profile, sim, rng, run).await)
    } else {
        None
    };
    if system == System::TeamArena {
        team_verdict(profile, sim, rng, run).await;
    }
    loop {
        let mut args = vec![
            json!(system.name()),
            json!(system.id()),
            json!("Alice"),
            Value::Null,
        ];
        if let Some(team) = &team {
            args.push(json!(team));
        }
        let joined = profile.core.call("joinTournament", args).await;
        run.step(format!("join: {joined:?}"));
        // Over by now (a battle's teams take a read first), a join is refused as it should be.
        if joined.is_err() && sim.event_finished() {
            return false;
        }
        // Not in the event's team, she joins the team first, as KChess's refusal says.
        if let Err(cause) = &joined
            && cause.kind == Some(kchess_contracts::ErrorKind::Refused)
            && let Some(team) = sim.event_team()
            && !sim.in_team(&team, "Alice")
        {
            run.step(format!("told: {}", cause.message));
            join_team(profile, sim, rng, run, &team).await;
            continue;
        }
        if let Err(cause) = &joined {
            assert_ne!(
                cause.kind,
                Some(kchess_contracts::ErrorKind::Refused),
                "Lichess refused a join: {run:?}, faults {:?}",
                sim.faults()
            );
        }
        if joined == Ok(json!(true)) {
            assert_eq!(
                kept(profile, system).await,
                Some(true),
                "a join that succeeded is not kept: {run:?}"
            );
            return true;
        }
        if sim.event_finished() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

/// Joins team `team` as Alice, again after a failure, with a word for its leaders when they
/// review who joins and its password when it has one; then waits until she is in, as the team's
/// page shows, while its leaders take their time.
async fn join_team(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run, team: &str) {
    let about = sim.teams().team(team).cloned().expect("the event's team");
    let message =
        (!about.open).then_some("I would like to play in the club's Swiss events, please.");
    for _ in 0..200 {
        let args = vec![
            json!("Alice"),
            json!(team),
            json!(message),
            json!(about.password),
        ];
        let joined = profile.core.call("joinTeam", args).await;
        run.step(format!("join team: {joined:?}"));
        match joined {
            Ok(Value::Bool(true)) => break,
            Err(cause) if cause.kind == Some(kchess_contracts::ErrorKind::Refused) => {
                panic!("the team turned Alice away: {run:?}")
            }
            _ => tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await,
        }
    }
    for _ in 0..200 {
        let read = profile
            .core
            .call("team", vec![json!(team), json!("Alice")])
            .await;
        if read
            .as_ref()
            .is_ok_and(|read| read["joined"] == json!(true))
        {
            run.step("in the team".to_string());
            return;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    panic!("never let into the team: {run:?}, teams {:?}", sim.teams());
}

/// Pauses in the event, again after a failure, until it succeeds (true) or the event is over.
async fn pause(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    let system = run.system;
    loop {
        let args = vec![json!(system.name()), json!(system.id()), json!("Alice")];
        let left = profile.core.call("leaveTournament", args).await;
        run.step(format!("pause: {left:?}"));
        if left == Ok(json!(true)) {
            assert_eq!(
                kept(profile, system).await,
                Some(false),
                "a pause that succeeded left the place kept: {run:?}"
            );
            return true;
        }
        if sim.event_finished() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

impl Run {
    fn step(&mut self, step: String) {
        self.steps.push(step);
    }
}

/// The event's team, which Alice is in or not: open to anyone (with a password, now and then), or
/// one whose leaders let her in a while after she asks.
fn event_team(rng: &mut Rng) -> Team {
    let open = rng.chance(50);
    let mut members = vec![("Carol".to_string(), 0)];
    if rng.chance(50) {
        members.push(("Alice".to_string(), 0));
    }
    Team {
        id: EVENT_TEAM.into(),
        name: "Club".into(),
        open,
        password: (open && rng.chance(50)).then(|| "rook".to_string()),
        leaders: vec!["Carol".into()],
        members,
        requests: Vec::new(),
        public_members: true,
        arenas: Vec::new(),
        swiss: Vec::new(),
        accepts_after: (!open).then(|| 10_000 + rng.below(120_000) as i64),
    }
}

/// Before joining an arena for a team's members, Alice reads whether she may (its verdicts, which
/// the app's Join follows); told she may not, she joins the team and reads it again until it says
/// she may. It never says she may when Lichess would refuse her.
async fn team_verdict(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) {
    let mut joined_team = false;
    for _ in 0..200 {
        let args = vec![
            json!("arena"),
            json!(System::TeamArena.id()),
            json!("Alice"),
            json!(1),
        ];
        if let Ok(detail) = profile.core.call("tournament", args).await {
            let accepted = &detail["verdicts"]["accepted"];
            run.step(format!("verdicts: {}", detail["verdicts"]));
            if accepted == &json!(true) {
                assert!(
                    sim.in_team(EVENT_TEAM, "Alice") || sim.event_joined(),
                    "told she may join though not in the team: {run:?}"
                );
                return;
            }
            if !joined_team && accepted == &json!(false) {
                join_team(profile, sim, rng, run, EVENT_TEAM).await;
                joined_team = true;
            }
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
    panic!(
        "never told she may join: {run:?}, faults {:?}",
        sim.faults()
    );
}

fn simulate(seed: u64, rng: &mut Rng, system: System) {
    paused(async {
        let started = Instant::now();
        let sim = match system {
            System::Arena => {
                SimLichess::new(seed).with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
            }
            System::TeamBattle => {
                // Two to four teams, some with a flair; Alice in one or two of them.
                let count = 2 + rng.below(3);
                let teams: Vec<(String, String, Option<String>)> = (0..count)
                    .map(|n| {
                        let flair = rng.chance(50).then(|| "activity.lichess".to_string());
                        (format!("team-{n}"), format!("Team {n}"), flair)
                    })
                    .collect();
                let mut alices = vec![teams[rng.below(count)].0.clone()];
                if rng.chance(30) {
                    let other = teams[rng.below(count)].0.clone();
                    if !alices.contains(&other) {
                        alices.push(other);
                    }
                }
                alices.sort();
                // Up to seven other players a team, each with the score they made.
                let others: Vec<(String, String, u64)> = teams
                    .iter()
                    .flat_map(|(team, _, _)| {
                        (0..rng.below(8))
                            .map(|n| (team.clone(), format!("{team}-p{n}"), rng.below(30) as u64))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                SimLichess::new(seed)
                    .with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
                    .with_battle(teams, alices, others)
            }
            System::Swiss => {
                // Up to six others, in half points and quarter tie-breaks, some titled.
                let field: Vec<SwissPlayer> = (0..rng.below(7))
                    .map(|n| SwissPlayer {
                        name: format!("Player{n}"),
                        points: rng.below(2 * ROUNDS + 1) as f64 / 2.0,
                        tie_break: rng.below(80) as f64 / 4.0,
                        rating: 1200 + rng.below(1200) as u32,
                        title: rng.chance(20).then(|| "IM".to_string()),
                    })
                    .collect();
                SimLichess::new(seed)
                    .with_swiss(system.id(), ROUNDS, INTERVAL, SCHOLAR.to_vec())
                    .with_teams(vec![event_team(rng)])
                    .with_event_team(EVENT_TEAM)
                    .with_swiss_field(field)
            }
            System::TeamArena => SimLichess::new(seed)
                .with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
                .with_teams(vec![event_team(rng)])
                .with_event_team(EVENT_TEAM),
        };
        let profile = open(&sim);
        let core = &profile.core;
        let mut run = Run {
            system,
            steps: Vec::new(),
        };
        // The app's startup check, then the stream it keeps open: Alice's while she takes
        // challenges, none otherwise until she joins.
        settles(
            || "the first check never answered".to_string(),
            async || core.call("resumeOnline", vec![]).await == Ok(Value::Null),
        )
        .await;
        let challenges_wanted = rng.chance(50);
        let account = if challenges_wanted { "Alice" } else { "" };
        core.call("stayConnected", vec![json!(account)])
            .await
            .unwrap();
        run.step(format!("challenges wanted: {challenges_wanted}"));
        // In the arena by the core's account, from a join that succeeded until a pause that did.
        let mut joined = join(&profile, &sim, rng, &mut run).await;
        let mut played: Vec<String> = Vec::new();
        loop {
            let context = |run: &Run| {
                format!(
                    "faults {:?}, paired {:?}, place {:?}, log {:?}, run {run:?}, Lichess was \
                     last asked {:?}",
                    sim.faults(),
                    sim.event_games(),
                    sim.event_place(),
                    sim.event_log(),
                    sim.seen().iter().rev().take(10).collect::<Vec<_>>()
                )
            };
            // Until it stops pairing: its lock then lasts until it finishes (`finishesAt`).
            if system.arena() && joined && sim.event_pairs() {
                let status = core.call("assistanceStatus", vec![]).await.unwrap();
                assert_ne!(
                    status,
                    json!("allowed"),
                    "help was lent while in the arena: {}",
                    context(&run)
                );
            }
            let next = sim
                .event_games()
                .into_iter()
                .find(|id| !played.contains(id));
            if let Some(id) = next {
                // Paired: the game comes to the board by itself, as Lichess's clock runs.
                settles(
                    || format!("pairing {id} never reached the board: {}", context(&run)),
                    async || board(&profile, &id).1 == "started",
                )
                .await;
                let live = play_live(&profile, &sim, &id, &SCHOLAR, rng).await;
                check_live(&profile, &sim, &id, &SCHOLAR, &live).await;
                run.step(format!("played {id}: {live:?}"));
                played.push(id);
                if rng.chance(25) && !sim.event_finished() {
                    joined = !pause(&profile, &sim, rng, &mut run).await;
                    tokio::time::sleep(Duration::from_millis(rng.below(30_000) as u64)).await;
                    if !sim.event_finished() {
                        joined = join(&profile, &sim, rng, &mut run).await;
                    }
                }
                continue;
            }
            if sim.event_finished() {
                break;
            }
            assert!(
                started.elapsed() < LENGTH + OVERTIME,
                "the arena never ended: {}",
                context(&run)
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let context = || format!("faults {:?}, run {run:?}", sim.faults());
        if tracing() {
            eprintln!(
                "{} requests, at {:?}, unanswered {:?}, paired {:?}, log {:?}, {}",
                sim.seen().len(),
                Instant::now() - started,
                sim.unknown(),
                sim.event_games(),
                sim.event_log(),
                context()
            );
        }
        // Every game the arena paired was played to its end.
        for id in sim.event_games() {
            assert!(sim.over(&id), "{id} is still on: {}", context());
        }
        // Looked up once it is over, the event is forgotten. Not looked up, an arena's lock ends
        // as it finishes all the same.
        if rng.chance(50) {
            settles(
                || format!("the finished event is still kept: {}", context()),
                async || {
                    let (name, id) = (json!(system.name()), json!(system.id()));
                    let args = vec![name, id, json!("Alice"), json!(1)];
                    core.call("tournament", args).await.is_ok()
                        && kept(&profile, system).await == Some(false)
                },
            )
            .await;
        }
        if system == System::TeamBattle {
            check_battle_standings(&profile, &sim, &context).await;
        }
        if system == System::Swiss {
            check_swiss_standings(&profile, &sim, &context).await;
        }
        assert_help_returns(core, &context).await;
        core.close().await;
    });
}

/// Once the Swiss event is over, its standings read as Lichess ranks its players: each one's rank,
/// name, title, rating and points, Alice's a point for each game she won. Read again after a
/// failure, as the page does.
async fn check_swiss_standings(profile: &Profile, sim: &SimLichess, context: &dyn Fn() -> String) {
    let want: Vec<Value> = sim
        .swiss_results()
        .into_iter()
        .map(|line| {
            let mut row = json!({ "rank": line["rank"], "name": line["username"],
                                  "rating": line["rating"], "score": line["points"] });
            if let Some(title) = line.get("title") {
                row["title"] = title.clone();
            }
            row
        })
        .collect();
    let mut failures = Vec::new();
    for _ in 0..100 {
        let args = vec![
            json!("swiss"),
            json!(System::Swiss.id()),
            json!("Alice"),
            json!(1),
        ];
        match profile.core.call("tournament", args).await {
            Ok(read) => {
                assert_eq!(
                    read["standing"],
                    json!(want),
                    "the standings: {}",
                    context()
                );
                return;
            }
            Err(cause) => failures.push(cause),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    panic!("the standings never read: {failures:?}, {}", context());
}

/// Once the battle is over, its teams' standings read as Lichess ranks them: each team's rank,
/// score and leaders, Alice's score counted for the team she joined with. Read again after a
/// failure, as the page does.
async fn check_battle_standings(profile: &Profile, sim: &SimLichess, context: &dyn Fn() -> String) {
    let want: Vec<Value> = sim
        .battle_standings()
        .into_iter()
        .map(|(rank, id, score, players)| {
            let players: Vec<Value> = players
                .into_iter()
                .map(|(name, score)| match battle_title(score) {
                    Some(title) => json!({ "name": name, "title": title, "score": score }),
                    None => json!({ "name": name, "score": score }),
                })
                .collect();
            json!({ "rank": rank, "id": id, "score": score, "players": players })
        })
        .collect();
    let mut failures = Vec::new();
    for _ in 0..100 {
        let read = profile
            .core
            .call("tournamentTeams", vec![json!(System::TeamBattle.id())])
            .await;
        match read {
            Ok(read) => {
                assert_eq!(read, json!(want), "the battle's standings: {}", context());
                return;
            }
            Err(cause) => failures.push(cause),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    panic!(
        "the battle's standings never read: {failures:?}, {}",
        context()
    );
}

/// Each fix fails within the first hundred seeds when taken out: 0 finds help lent while in the
/// arena between games (`session/arenas.rs`); 5 help locked after the arena ended unseen, its end
/// never read from Lichess's start and length; 8 the same once the details failed to load after
/// joining and were never asked again (`Core::learn_end_later`); and 25 a pairing that never
/// reached the board, its start come while the last game was still ending with the stream that
/// would have said it ended down (`OnlineSession::open_queued`).
#[test]
fn random_arenas_bring_every_pairing_to_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::Arena);
    });
}

/// An arena between teams, Alice in one or two of its teams: she joins with one of them, read from
/// the event's details as Lichess sends them, and once it is over the teams' standings read as
/// Lichess ranks them, her points counted for her team. Seed 0 fails when the teams, `[name, flair]` each,
/// read as no team battle (`RawTeamName`), and when a join sends no team, which Lichess refuses
/// ("Missing team").
#[test]
fn random_team_battles_bring_every_pairing_to_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::TeamBattle);
    });
}

/// A Swiss event of a team Alice is in or not: Lichess turns her away until she joins it, open
/// to anyone (with its password, now and then) or letting her in a while after she asks. Seed 0
/// fails when a finished Swiss event is not forgotten once looked up (`Core::tournament` forgot
/// only an arena's).
/// An arena only a team's members join, Alice in the team or not: she reads whether she may join,
/// and joins the team first when she may not.
#[test]
fn random_team_arenas_bring_every_pairing_to_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::TeamArena);
    });
}

#[test]
fn random_swiss_events_bring_every_pairing_to_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::Swiss);
    });
}
