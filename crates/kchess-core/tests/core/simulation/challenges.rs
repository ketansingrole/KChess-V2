//! Challenges both ways, a few to a seed, and the games they start.
//!
//! - Alice challenges Bob (`startOnline`). Now and then the player gives up on it: they cancel
//!   (`cancelOnline`) while Bob thinks, or the call is dropped before it answers, as a closed
//!   window drops it. Bob accepts, declines or leaves it unanswered.
//! - Bob challenges Alice, to a real-time or a correspondence game, and sometimes withdraws it.
//!   The player waits for it in the inbox (`challenges`) and accepts or declines it.
//! - In `random_correspondence_challenges_are_played_out`, every challenge is to a correspondence
//!   game: Alice's is made at once and waits on Lichess, among the player's challenges even when
//!   the call was dropped, until Bob answers it or the player withdraws it (`cancelChallenge`);
//!   each accepted game is opened from the account's games and played out. Its seed 522 found a
//!   withdrawn challenge left in the list for good: a listing asked again after a failure was
//!   taken as older than what the stream had said before it was asked.
//!
//! After every seed: a challenge the player gave up on is withdrawn on Lichess, unless Bob
//! answered first; one they kept and Bob accepted comes to the board; each answer went to Lichess
//! at most once a call; a challenge the player answered, or Bob withdrew, leaves the inbox; an
//! accepted real-time game is played to its end as in `live`; and help stays locked while a
//! real-time game is on. By correspondence: Alice's challenge is listed until it is settled, a
//! withdrawal that succeeds leaves it withdrawn on Lichess (or answered by Bob first), and every
//! accepted game is listed and played to its end.

use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{
    assert_help_locked, board, check_live, open, paused, play_live, resume, settles, tracing,
};
use crate::lichess_sim::{SimLichess, Speed, Standing};
use crate::signed_in::Profile;

/// The Scholar's mate: seven plies, white mates.
const SCHOLAR: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
/// Challenges a seed makes, both ways.
const EPISODES: usize = 4;

/// The games a seed's challenges are for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Games {
    /// Alice's real-time; Bob's real-time or by correspondence, his correspondence games only
    /// listed once accepted.
    Mixed,
    /// Correspondence both ways, each accepted game played out.
    Correspondence,
}

/// What the player did in one seed, printed when a check fails.
#[derive(Debug, Default)]
struct Run {
    /// Each step, in order.
    steps: Vec<String>,
    /// How often the player asked for each answer to each challenge.
    asked: Vec<(String, &'static str)>,
}

impl Run {
    fn step(&mut self, step: String) {
        self.steps.push(step);
    }

    fn asked(&self, id: &str, action: &str) -> usize {
        self.asked
            .iter()
            .filter(|(asked, what)| asked == id && *what == action)
            .count()
    }
}

/// The player's inbox as the core lists it.
async fn inbox(profile: &Profile) -> Vec<Value> {
    profile
        .core
        .call("challenges", vec![])
        .await
        .ok()
        .and_then(|listed| listed.as_array().cloned())
        .unwrap_or_default()
}

fn listed(inbox: &[Value], id: &str) -> bool {
    inbox.iter().any(|challenge| challenge["id"] == json!(id))
}

/// Plays real-time game `id` to its end once the board shows it, and checks it as `live` does.
async fn play_out(profile: &Profile, sim: &SimLichess, id: &str, rng: &mut Rng, run: &mut Run) {
    let live = play_live(profile, sim, id, &SCHOLAR, rng).await;
    check_live(profile, sim, id, &SCHOLAR, &live).await;
    run.step(format!("played {id}: {live:?}"));
}

/// Alice challenges Bob, and the player maybe gives up on it.
async fn challenge_bob(
    profile: &Profile,
    sim: &SimLichess,
    games: Games,
    rng: &mut Rng,
    run: &mut Run,
) {
    if games == Games::Correspondence {
        return correspond_with_bob(profile, sim, rng, run).await;
    }
    let core = &profile.core;
    let seek = json!({ "minutes": 10, "increment": 0, "color": "white", "rated": false,
                       "target": "bob" });
    let before: Vec<String> = sim.challenges().into_iter().map(|c| c.id).collect();
    let call = core.call("startOnline", vec![seek]);
    // Now and then a window closes while the challenge is being sent: the call is dropped.
    let patience = if rng.chance(20) {
        Duration::from_millis(rng.below(3_000) as u64)
    } else {
        Duration::MAX
    };
    let (started, abandon) = match tokio::time::timeout(patience, call).await {
        Ok(outcome) => (outcome.map_err(|cause| cause.message), false),
        Err(_) => (Err("abandoned".to_string()), true),
    };
    tokio::time::sleep(Duration::from_millis(rng.below(4_000) as u64)).await;
    // The challenge the call named; an abandoned or failed one may have been created all the
    // same, even after a later episode began (the end checks those).
    let created = match &started {
        Ok(answer) => answer["id"].as_str().map(str::to_string),
        Err(_) => sim
            .challenges()
            .into_iter()
            .find(|challenge| !challenge.incoming && !before.contains(&challenge.id))
            .map(|challenge| challenge.id),
    };
    let started = started.map(|_| ());
    let gave_up = abandon || (started.is_ok() && rng.chance(40));
    if gave_up && !abandon {
        core.call("cancelOnline", vec![]).await.unwrap();
    }
    run.step(format!(
        "challenged Bob: {started:?}, created {created:?}, gave up {gave_up} (abandoned \
         {abandon})"
    ));
    let Some(id) = created else {
        return;
    };
    let context = |run: &Run| {
        format!(
            "{id}: faults {:?}, run {run:?}, Lichess was last asked {:?}, the core logged last \
             {:?}",
            sim.faults(),
            sim.seen().iter().rev().take(12).collect::<Vec<_>>(),
            profile
                .host
                .logs
                .lock()
                .unwrap()
                .iter()
                .rev()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
        )
    };
    if gave_up {
        // Withdrawn on Lichess, unless Bob answered first.
        settles(
            || format!("a challenge given up on stayed open: {}", context(run)),
            async || {
                sim.challenge(&id)
                    .is_some_and(|c| c.standing != Standing::Open)
            },
        )
        .await;
        if sim.challenge(&id).map(|c| c.standing) == Some(Standing::Accepted) {
            // Bob's game started anyway: it is played, so help stays locked until it ends.
            assert_help_locked(core, sim, &|| context(run)).await;
            let started = Instant::now();
            if resume(profile, sim, &id, started).await {
                play_out(profile, sim, &id, rng, run).await;
            }
        }
        return;
    }
    if started.is_err() {
        return;
    }
    // Kept: once Bob accepts, the game comes to the board.
    let since = Instant::now();
    while sim.challenge(&id).map(|c| c.standing) == Some(Standing::Open)
        && since.elapsed() < Duration::from_secs(30)
    {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    match sim.challenge(&id).map(|c| c.standing) {
        Some(Standing::Accepted) => {
            settles(
                || {
                    format!(
                        "an accepted challenge's game never reached the board: {}",
                        context(run)
                    )
                },
                async || board(profile, &id).1 == "started",
            )
            .await;
            play_out(profile, sim, &id, rng, run).await;
        }
        Some(Standing::Open) => {
            // Bob left it: the player withdraws it.
            core.call("cancelOnline", vec![]).await.unwrap();
            settles(
                || format!("a cancelled challenge stayed open: {}", context(run)),
                async || {
                    sim.challenge(&id)
                        .is_some_and(|c| c.standing != Standing::Open)
                },
            )
            .await;
        }
        _ => {}
    }
}

/// The context of a failed check about challenge `id`.
fn context(profile: &Profile, sim: &SimLichess, id: &str, run: &Run) -> String {
    format!(
        "{id}: faults {:?}, run {run:?}, Lichess was last asked {:?}, the core logged last {:?}",
        sim.faults(),
        sim.seen().iter().rev().take(12).collect::<Vec<_>>(),
        profile
            .host
            .logs
            .lock()
            .unwrap()
            .iter()
            .rev()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
    )
}

/// Opens correspondence game `id` once the account's games list it, and plays it out.
async fn play_correspondence(
    profile: &Profile,
    sim: &SimLichess,
    id: &str,
    rng: &mut Rng,
    run: &mut Run,
) {
    let core = &profile.core;
    settles(
        || {
            format!(
                "an accepted correspondence game is not listed: {}",
                context(profile, sim, id, run)
            )
        },
        async || {
            let games = core.call("ongoingGames", vec![]).await.unwrap_or_default();
            games
                .as_array()
                .is_some_and(|games| games.iter().any(|game| game["gameId"] == json!(id)))
        },
    )
    .await;
    if resume(profile, sim, id, Instant::now()).await {
        play_out(profile, sim, id, rng, run).await;
    }
}

/// The player withdraws their challenge `id` from their challenges, again while it stays open
/// there: once a withdrawal succeeds, Lichess holds it withdrawn, or answered by Bob first.
async fn withdraw(profile: &Profile, sim: &SimLichess, id: &str, run: &mut Run) {
    let since = Instant::now();
    while sim.challenge(id).map(|c| c.standing) == Some(Standing::Open) {
        assert!(
            since.elapsed() < super::SETTLE,
            "a challenge could not be withdrawn: {}",
            context(profile, sim, id, run)
        );
        if listed(&inbox(profile).await, id) {
            let withdrawn = profile.core.call("cancelChallenge", vec![json!(id)]).await;
            run.step(format!("withdrew {id}: {withdrawn:?}"));
            if withdrawn.is_ok() {
                assert_ne!(
                    sim.challenge(id).map(|c| c.standing),
                    Some(Standing::Open),
                    "withdrawn, but open on Lichess: {}",
                    context(profile, sim, id, run)
                );
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Alice challenges Bob to a correspondence game: it is made at once and waits for Bob on
/// Lichess, in the player's challenges, even when the call was dropped. The player maybe
/// withdraws it; one Bob accepts is played out.
async fn correspond_with_bob(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) {
    let seek = json!({ "minutes": 10, "increment": 0, "days": 3, "color": "white",
                       "rated": false, "target": "bob" });
    let before: Vec<String> = sim.challenges().into_iter().map(|c| c.id).collect();
    let call = profile.core.call("startOnline", vec![seek]);
    let patience = if rng.chance(20) {
        Duration::from_millis(rng.below(3_000) as u64)
    } else {
        Duration::MAX
    };
    let started = match tokio::time::timeout(patience, call).await {
        Ok(outcome) => outcome.map_err(|cause| cause.message),
        Err(_) => Err("abandoned".to_string()),
    };
    // Lichess may have made it all the same when the call failed or was dropped.
    tokio::time::sleep(Duration::from_millis(rng.below(4_000) as u64)).await;
    let created = sim
        .challenges()
        .into_iter()
        .find(|challenge| !challenge.incoming && !before.contains(&challenge.id))
        .map(|challenge| challenge.id);
    if let Ok(answer) = &started {
        assert_eq!(
            answer["id"].as_str(),
            created.as_deref(),
            "startOnline named another challenge: {run:?}"
        );
    }
    let gave_up = rng.chance(40);
    run.step(format!(
        "challenged Bob by correspondence: {started:?}, created {created:?}, gives up {gave_up}"
    ));
    let Some(id) = created else {
        return;
    };
    // It shows among the player's challenges until Bob answers it.
    settles(
        || {
            format!(
                "a correspondence challenge is not listed: {}",
                context(profile, sim, &id, run)
            )
        },
        async || {
            sim.challenge(&id).map(|c| c.standing) != Some(Standing::Open)
                || listed(&inbox(profile).await, &id)
        },
    )
    .await;
    if !gave_up {
        let since = Instant::now();
        while sim.challenge(&id).map(|c| c.standing) == Some(Standing::Open)
            && since.elapsed() < Duration::from_secs(30)
        {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
    // Given up on, or left unanswered by Bob: the player withdraws it.
    withdraw(profile, sim, &id, run).await;
    settles(
        || {
            format!(
                "a settled correspondence challenge stayed listed: {}",
                context(profile, sim, &id, run)
            )
        },
        async || !listed(&inbox(profile).await, &id),
    )
    .await;
    if sim.challenge(&id).map(|c| c.standing) == Some(Standing::Accepted) && !sim.aborted(&id) {
        play_correspondence(profile, sim, &id, rng, run).await;
    }
}

/// Bob challenges Alice; the player answers from the inbox.
async fn bob_challenges(
    profile: &Profile,
    sim: &SimLichess,
    episode: usize,
    games: Games,
    rng: &mut Rng,
    run: &mut Run,
) {
    let core = &profile.core;
    let id = format!("Bob{episode:05}");
    let speed = if games == Games::Correspondence || rng.chance(30) {
        Speed::Correspondence
    } else {
        Speed::Rapid
    };
    let withdraw = rng
        .chance(30)
        .then(|| Duration::from_millis(rng.below(20_000) as u64));
    sim.bob_challenges(&id, speed, SCHOLAR.to_vec(), withdraw);
    let context = |run: &Run| {
        format!(
            "{id}: faults {:?}, run {run:?}, Lichess was last asked {:?}, the core logged last \
             {:?}",
            sim.faults(),
            sim.seen().iter().rev().take(12).collect::<Vec<_>>(),
            profile
                .host
                .logs
                .lock()
                .unwrap()
                .iter()
                .rev()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
        )
    };
    // It reaches the inbox, unless Bob withdraws it first.
    settles(
        || format!("a challenge never reached the inbox: {}", context(run)),
        async || {
            sim.challenge(&id).map(|c| c.standing) != Some(Standing::Open)
                || listed(&inbox(profile).await, &id)
        },
    )
    .await;
    if !listed(&inbox(profile).await, &id) {
        run.step(format!("{id} withdrawn before it was seen"));
    } else {
        tokio::time::sleep(Duration::from_millis(rng.below(10_000) as u64)).await;
        let accept = rng.chance(60);
        let (method, action, args) = if accept {
            ("acceptChallenge", "accept", vec![json!(id)])
        } else {
            (
                "declineChallenge",
                "decline",
                vec![json!(id), json!("generic")],
            )
        };
        run.asked.push((id.clone(), action));
        let answered = core.call(method, args).await;
        run.step(format!("{action} {id} ({speed:?}): {answered:?}"));
        let standing = sim.challenge(&id).map(|c| c.standing);
        if answered.is_ok() {
            let wanted = if accept {
                Standing::Accepted
            } else {
                Standing::Declined
            };
            assert_eq!(standing, Some(wanted), "{}", context(run));
        } else {
            // Refused: Lichess did not do it, and the call tells why.
            assert!(
                !sim.answers(&id)
                    .iter()
                    .any(|(what, done)| *what == action && *done),
                "{action} done on Lichess though the call failed: {}",
                context(run)
            );
        }
        if accept && standing == Some(Standing::Accepted) && speed == Speed::Rapid {
            settles(
                || format!("an accepted game never reached the board: {}", context(run)),
                async || board(profile, &id).1 == "started",
            )
            .await;
            play_out(profile, sim, &id, rng, run).await;
        }
        if accept && standing == Some(Standing::Accepted) && games == Games::Correspondence {
            play_correspondence(profile, sim, &id, rng, run).await;
        } else if accept && standing == Some(Standing::Accepted) && speed == Speed::Correspondence {
            settles(
                || {
                    format!(
                        "an accepted correspondence game is not listed: {}",
                        context(run)
                    )
                },
                async || {
                    let games = core.call("ongoingGames", vec![]).await.unwrap_or_default();
                    games
                        .as_array()
                        .is_some_and(|games| games.iter().any(|game| game["gameId"] == json!(id)))
                },
            )
            .await;
        }
    }
    // An answered or withdrawn challenge leaves the inbox.
    settles(
        || format!("a settled challenge stayed in the inbox: {}", context(run)),
        async || {
            sim.challenge(&id).map(|c| c.standing) == Some(Standing::Open)
                || !listed(&inbox(profile).await, &id)
        },
    )
    .await;
    if sim.challenge(&id).map(|c| c.standing) == Some(Standing::Open) {
        // Neither answered nor withdrawn: Bob takes it back so the next episode starts clear.
        run.step(format!("{id} still open"));
    }
}

/// Runs one seed and returns what Lichess was asked, when and with what answer, and what the
/// player did: the same for every run of the seed.
fn simulate(seed: u64, rng: &mut Rng, games: Games) -> String {
    let mut trace = String::new();
    paused(async {
        let started = Instant::now();
        let sim = SimLichess::new(seed).with_outgoing(vec![SCHOLAR.to_vec(); EPISODES]);
        let profile = open(&sim);
        let mut run = Run::default();
        // The app checks for a game on start, and the Online page keeps Alice's event stream
        // open while she takes challenges.
        settles(
            || "the first check never answered".to_string(),
            async || profile.core.call("resumeOnline", vec![]).await == Ok(Value::Null),
        )
        .await;
        profile
            .core
            .call("stayConnected", vec![json!("Alice")])
            .await
            .unwrap();
        for episode in 0..EPISODES {
            if rng.chance(50) {
                challenge_bob(&profile, &sim, games, rng, &mut run).await;
            } else {
                bob_challenges(&profile, &sim, episode, games, rng, &mut run).await;
            }
        }
        let context = || format!("faults {:?}, run {run:?}", sim.faults());
        if tracing() {
            eprintln!(
                "{} requests, at {:?}, unanswered {:?}, challenges {:?}, {}",
                sim.seen().len(),
                Instant::now() - started,
                sim.unknown(),
                sim.challenges(),
                context()
            );
        }
        // Each answer went to Lichess at most once a call.
        for challenge in sim.challenges() {
            for action in ["accept", "decline"] {
                let sent = sim
                    .answers(&challenge.id)
                    .iter()
                    .filter(|(what, _)| *what == action)
                    .count();
                let asked = run.asked(&challenge.id, action);
                assert!(
                    sent <= asked,
                    "{action} {} sent {sent} times for {asked} asked: {}",
                    challenge.id,
                    context()
                );
            }
        }
        assert!(sim.live_games().is_empty(), "{}", context());
        // No challenge of Alice's is left open: each was answered, kept until Bob answered, or
        // withdrawn, an abandoned one too.
        settles(
            || format!("a challenge of Alice's stayed open: {}", context()),
            async || {
                sim.challenges()
                    .iter()
                    .all(|challenge| challenge.incoming || challenge.standing != Standing::Open)
            },
        )
        .await;
        // The app reads the ongoing games again whenever the core says they changed: that check
        // is what settles a withdrawal Lichess never confirmed.
        let mut heard = 0;
        settles(
            || {
                format!(
                    "help still locked after the games ended: {}; Lichess was last asked {:?}",
                    context(),
                    sim.seen().iter().rev().take(10).collect::<Vec<_>>()
                )
            },
            async || {
                let changed = profile
                    .events()
                    .iter()
                    .filter(|(name, _)| name == "online:ongoing-changed")
                    .count();
                if changed > heard {
                    heard = changed;
                    profile.core.call("ongoingGames", vec![]).await.ok();
                }
                profile.core.call("assistanceStatus", vec![]).await.unwrap() == json!("allowed")
            },
        )
        .await;
        profile.core.close().await;
        let asked: Vec<_> = sim
            .seen()
            .iter()
            .map(|seen| {
                (
                    seen.method.clone(),
                    seen.path.clone(),
                    seen.at - started,
                    seen.status,
                )
            })
            .collect();
        trace = format!("{asked:?}, {:?}", run.steps);
    });
    trace
}

#[test]
fn random_challenges_settle_and_their_games_reach_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Games::Mixed);
    });
}

#[test]
fn random_correspondence_challenges_are_played_out() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Games::Correspondence);
    });
}

/// Seeds past the first hundred that each found a failure, replayed every run. Within the first
/// hundred, seed 2 finds an accept answered "Attachment cancelled." though its game opened, 9 a
/// withdrawal whose lost answer was never sent again, 47 help lent while a game started from a
/// challenge abandoned as it was sent, and 61 a withdrawal Lichess no longer knew of left help
/// locked though it never became a game. Each seed is the first to fail with its fix taken out.
#[test]
fn challenge_failures_found_past_the_first_hundred_seeds_stay_fixed() {
    for seed in [
        // A challenge withdrawn while the event stream was down stayed in the inbox: the stream
        // replays only open challenges when it reopens.
        1326,
        // Bob withdrew a challenge as it was answered: Lichess's "not found" left it there.
        1328,
        // Help was lent while the game of a challenge being withdrawn was on: its stream ended
        // with the withdrawal, before Lichess confirmed it.
        1769,
        // The listing that drops such challenges failed once and was never asked again.
        2266,
    ] {
        // As `random::check` runs seed `seed`.
        let mut rng = Rng::new(seed);
        let derived = rng.next_u64();
        simulate(derived, &mut rng, Games::Mixed);
    }
}

/// A seed runs the same however many runs the process made before it. Lichess's 429 cooldowns
/// were timed from a start the first runtime took for the whole process: once seed 0 had set it
/// late on its clock, seed 41's runtime, started after it, read its own clock as before that
/// start, and a cooldown there lasted as long as the real time between the runtimes made it.
/// Seed 41 ran otherwise after the seeds before it than alone, and failed on a loaded machine.
#[test]
fn a_seed_runs_the_same_after_other_seeds() {
    // As `random::check` runs seed `seed`.
    let run = |seed| {
        let mut rng = Rng::new(seed);
        let derived = rng.next_u64();
        simulate(derived, &mut rng, Games::Correspondence)
    };
    run(0);
    let first = run(41);
    assert!(run(41) == first, "seed 41 ran otherwise the second time");
}

/// A correspondence seed past the first fifty that found a failure, replayed every run: a
/// withdrawal whose answer was lost left the challenge in the list for good, as the listing asked
/// again after a failure counted as older than the stream's replay before it.
#[test]
fn correspondence_challenge_failures_stay_fixed() {
    // As `random::check` runs seed 522.
    let mut rng = Rng::new(522);
    let derived = rng.next_u64();
    simulate(derived, &mut rng, Games::Correspondence);
}
