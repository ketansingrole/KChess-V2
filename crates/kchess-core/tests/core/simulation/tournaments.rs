//! A tournament, start to finish, an arena or a Swiss event: the player joins it, plays each game
//! Lichess pairs them into, and between games now and then pauses (withdraws) and comes back. An
//! arena pairs Alice a moment after each game ends, so the next game's start can reach KChess
//! while the last one is still ending on the board; a Swiss event pairs her once a round, each
//! round a while after the last one's game ended, and a round she is out of goes on without her.
//! The app keeps Alice's event stream open as it does: for challenges when they are wanted, and
//! otherwise only because she joined.
//!
//! After every seed: every game the event paired reached the board on its own and was played to
//! its end, each checked as `live` checks a game; a join or a pause that succeeded is what the
//! core keeps of Alice's place; the finished event is forgotten once looked up; and help came
//! back, looked up or not. In an arena, help was never lent from a join that succeeded until a
//! pause that did either, as Lichess may pair her any moment and its stream can take a minute to
//! say so.

use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{assert_help_returns, board, check_live, open, paused, play_live, settles, tracing};
use crate::lichess_sim::SimLichess;
use crate::signed_in::Profile;

/// Which tournament a run plays.
#[derive(Clone, Copy, Debug, PartialEq)]
enum System {
    Arena,
    Swiss,
}

impl System {
    /// Its name in the core's calls.
    fn name(self) -> &'static str {
        match self {
            System::Arena => "arena",
            System::Swiss => "swiss",
        }
    }

    fn id(self) -> &'static str {
        match self {
            System::Arena => "Arena123",
            System::Swiss => "Swiss123",
        }
    }
}

/// How long the arena pairs, on the paused clock, from Alice's first join.
const LENGTH: Duration = Duration::from_secs(4 * 60);
/// The Swiss event's rounds, and the rest before each.
const ROUNDS: usize = 5;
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

/// Joins the event, again after a failure as a person would, until it succeeds (true) or the
/// event is over.
async fn join(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    let system = run.system;
    loop {
        let args = vec![
            json!(system.name()),
            json!(system.id()),
            json!("Alice"),
            Value::Null,
        ];
        let joined = profile.core.call("joinTournament", args).await;
        run.step(format!("join: {joined:?}"));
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

fn simulate(seed: u64, rng: &mut Rng, system: System) {
    paused(async {
        let started = Instant::now();
        let sim = match system {
            System::Arena => {
                SimLichess::new(seed).with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
            }
            System::Swiss => {
                SimLichess::new(seed).with_swiss(system.id(), ROUNDS, INTERVAL, SCHOLAR.to_vec())
            }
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
            if system == System::Arena && joined && sim.event_pairs() {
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
        assert_help_returns(core, &context).await;
        core.close().await;
    });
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

/// Seed 0 fails when a finished Swiss event is not forgotten once looked up (`Core::tournament`
/// forgot only an arena's).
#[test]
fn random_swiss_events_bring_every_pairing_to_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::Swiss);
    });
}
