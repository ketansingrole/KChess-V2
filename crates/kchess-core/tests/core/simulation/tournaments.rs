//! An arena, start to finish: the player joins it, plays each game Lichess pairs them into, and
//! between games now and then pauses (withdraws) and comes back. Lichess pairs Alice a moment
//! after each game ends, so the next game's start can reach KChess while the last one is still
//! ending on the board. The app keeps Alice's event stream open as it does: for challenges when
//! they are wanted, and otherwise only because she joined.
//!
//! After every seed: every game the arena paired reached the board on its own and was played to
//! its end, each checked as `live` checks a game; a join or a pause that succeeded is what the
//! core keeps of Alice's place; help was never lent from a join that succeeded until a pause
//! that did, as Lichess may pair her any moment and its stream can take a minute to say so; the
//! finished arena is forgotten once looked up; and help came back, looked up or not.

use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{assert_help_returns, board, check_live, open, paused, play_live, settles, tracing};
use crate::lichess_sim::SimLichess;
use crate::signed_in::Profile;

const ARENA: &str = "Arena123";
/// How long the arena pairs, on the paused clock, from Alice's first join.
const LENGTH: Duration = Duration::from_secs(4 * 60);
/// The Scholar's mate: seven plies, white mates.
const SCHOLAR: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
/// The longest the arena may take, on the paused clock, past its length.
const OVERTIME: Duration = Duration::from_secs(30 * 60);

/// What the player did in one seed, printed when a check fails.
#[derive(Debug, Default)]
struct Run {
    steps: Vec<String>,
}

/// Whether the core keeps Alice's place in the arena.
async fn kept(profile: &Profile) -> Option<bool> {
    let joined = profile.core.call("joinedTournaments", vec![]).await.ok()?;
    Some(
        joined
            .as_array()?
            .iter()
            .any(|entry| entry["id"] == json!(ARENA)),
    )
}

/// Joins the arena, again after a failure as a person would, until it succeeds (true) or the
/// arena is over.
async fn join(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    loop {
        let args = vec![json!("arena"), json!(ARENA), json!("Alice"), Value::Null];
        let joined = profile.core.call("joinTournament", args).await;
        run.step(format!("join: {joined:?}"));
        if joined == Ok(json!(true)) {
            assert_eq!(
                kept(profile).await,
                Some(true),
                "a join that succeeded is not kept: {run:?}"
            );
            return true;
        }
        if sim.arena_finished() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

/// Pauses in the arena, again after a failure, until it succeeds (true) or the arena is over.
async fn pause(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    loop {
        let args = vec![json!("arena"), json!(ARENA), json!("Alice")];
        let left = profile.core.call("leaveTournament", args).await;
        run.step(format!("pause: {left:?}"));
        if left == Ok(json!(true)) {
            assert_eq!(
                kept(profile).await,
                Some(false),
                "a pause that succeeded left the place kept: {run:?}"
            );
            return true;
        }
        if sim.arena_finished() {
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

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let started = Instant::now();
        let sim = SimLichess::new(seed).with_arena(ARENA, LENGTH, SCHOLAR.to_vec());
        let profile = open(&sim);
        let core = &profile.core;
        let mut run = Run::default();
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
                    sim.arena_games(),
                    sim.arena_place(),
                    sim.arena_log(),
                    sim.seen().iter().rev().take(10).collect::<Vec<_>>()
                )
            };
            // Until it stops pairing: its lock then lasts until it finishes (`finishesAt`).
            if joined && sim.arena_pairs() {
                let status = core.call("assistanceStatus", vec![]).await.unwrap();
                assert_ne!(
                    status,
                    json!("allowed"),
                    "help was lent while in the arena: {}",
                    context(&run)
                );
            }
            let next = sim
                .arena_games()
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
                if rng.chance(25) && !sim.arena_finished() {
                    joined = !pause(&profile, &sim, rng, &mut run).await;
                    tokio::time::sleep(Duration::from_millis(rng.below(30_000) as u64)).await;
                    if !sim.arena_finished() {
                        joined = join(&profile, &sim, rng, &mut run).await;
                    }
                }
                continue;
            }
            if sim.arena_finished() {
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
                sim.arena_games(),
                sim.arena_log(),
                context()
            );
        }
        // Every game the arena paired was played to its end.
        for id in sim.arena_games() {
            assert!(sim.over(&id), "{id} is still on: {}", context());
        }
        // Looked up once it is over, the arena is forgotten. Not looked up, its lock ends as it
        // finishes all the same.
        if rng.chance(50) {
            settles(
                || format!("the finished arena is still kept: {}", context()),
                async || {
                    let args = vec![json!("arena"), json!(ARENA), json!("Alice"), json!(1)];
                    core.call("tournament", args).await.is_ok()
                        && kept(&profile).await == Some(false)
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
        simulate(seed, rng);
    });
}
