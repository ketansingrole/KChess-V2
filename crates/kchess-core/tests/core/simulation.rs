//! Seeded simulations of a live Lichess game: the real core plays a whole game against Lichess
//! in memory (`lichess_sim`) on the paused clock, on a network the seed makes slow, lossy or both,
//! while a player moves whenever the board the core reports says it is their turn, as a person at
//! the board would: now and then with a double click, again after a failed try, and leaving the
//! game and coming back to it. Each seed is a different interleaving of answers, the opponent's
//! moves, split lines, dropped and silent streams, and lost, failed and throttled moves; a game
//! takes a few milliseconds. `SEED=<n>` replays one run exactly, `ITERATIONS=<n>` tries more and
//! `SIM_TRACE=1` prints what each run did.
//!
//! After every seed: no move was sent more often than the player tried it (an ambiguous answer
//! or a double click never sends it again), Lichess never refused a move the player tried once,
//! help stayed locked while the game was on, the player's absences included, and came back once
//! it was over, and the board the core reported came to show Lichess's whole game.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use crate::lichess_sim::{self, GAME, MoveFate, SimLichess};
use crate::signed_in::{self, Profile};
use kchess_core::Core;
use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};

/// Légal's mate: thirteen plies, white mates.
const SCRIPT: [&str; 13] = [
    "e2e4", "e7e5", "g1f3", "d7d6", "f1c4", "c8g4", "b1c3", "g7g6", "f3e5", "g4d1", "c4f7", "e8e7",
    "c3d5",
];
/// The longest the game may take, on the paused clock, before the board counts as stuck.
const DEADLINE: Duration = Duration::from_secs(30 * 60);

/// The board as the core last reported it: its moves, and its status. A finish the event stream
/// reports ends the game as the app's online game reads it (`kchess_domain::online_game`), even
/// before the game's own stream says so.
fn board(profile: &Profile) -> (Vec<String>, String) {
    let mut finished: Option<String> = None;
    for (name, event) in profile.events().into_iter().rev() {
        if name != "online:event" {
            continue;
        }
        if event["type"] == json!("gameFinish") && event["game"]["gameId"] == json!(GAME) {
            let status = event["game"]["status"]["name"]
                .as_str()
                .unwrap_or("finished");
            finished.get_or_insert_with(|| status.to_string());
            continue;
        }
        if event["id"] != json!(GAME) {
            continue;
        }
        let state = match event["type"].as_str() {
            Some("gameFull") => &event["state"],
            Some("gameState") => &event,
            _ => continue,
        };
        let moves = state["moves"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let status = state["status"].as_str().unwrap_or_default().to_string();
        return (moves, finished.unwrap_or(status));
    }
    (Vec::new(), finished.unwrap_or_default())
}

/// What happened in one seed's run, printed when it fails.
#[derive(Debug, Default)]
struct Run {
    /// How often the player tried each move: a double click is one try of two calls.
    tries: BTreeMap<&'static str, usize>,
    /// Each call's outcome, with the move it was for.
    outcomes: Vec<(&'static str, Result<(), String>)>,
    /// How often the player left the game and came back.
    left: usize,
    /// The game ended while the player was away: the board never heard.
    ended_away: bool,
}

/// Resumes the game, asking again while Lichess is unavailable, as the app's button would:
/// false when Lichess says no game is on, which it says only once the game is over.
async fn resume(profile: &Profile, sim: &SimLichess, started: tokio::time::Instant) -> bool {
    loop {
        let outcome = profile.core.call("resumeOnline", vec![]).await;
        match &outcome {
            Ok(resumed) if resumed["id"] == json!(GAME) => return true,
            Ok(Value::Null) => {
                assert!(sim.over(), "no game to resume while Lichess has it on");
                return false;
            }
            _ => {}
        }
        let logs: Vec<String> = profile.host.logs.lock().unwrap().clone();
        assert!(
            started.elapsed() < DEADLINE,
            "the game never resumed: {outcome:?}; Lichess was last asked {:?}; the core logged \
             last {:?}",
            sim.seen().iter().rev().take(8).collect::<Vec<_>>(),
            logs.iter().rev().take(8).collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Help is not lent while Lichess's game is on. Lichess's game, not the board, says whether it is
/// on: the board may lag a game already over. The game is over for good once it is, so a game
/// still on after the answer was on throughout.
async fn assert_help_locked(core: &Core, sim: &SimLichess, run: &Run) {
    let assistance = core.call("assistanceStatus", vec![]).await.unwrap();
    assert!(
        sim.over() || assistance != json!("allowed"),
        "help was lent during the live game at {} plies (run {run:?})",
        sim.played().len()
    );
}

async fn play(seed: u64, rng: &mut Rng) -> (Profile, SimLichess, Run) {
    let sim = SimLichess::new(seed, SCRIPT.to_vec());
    let profile = signed_in::open_simulated(
        lichess_sim::ORIGIN,
        Arc::new(sim.clone()) as Arc<dyn kchess_core::net::Transport>,
    );
    let core = Arc::clone(&profile.core);
    let mut run = Run::default();
    let started = tokio::time::Instant::now();
    assert!(resume(&profile, &sim, started).await, "the game was on");
    // The ply the player last tried a move at, until they may try it again.
    let mut waited_on: Option<usize> = None;
    loop {
        let (moves, status) = board(&profile);
        if status == "mate" {
            break;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "the board is stuck at {moves:?} ({status}) while Lichess has {:?} \
             (faults {:?}, run {run:?}, unanswered paths {:?})",
            sim.played(),
            sim.faults(),
            sim.unknown(),
        );
        assert_help_locked(&core, &sim, &run).await;
        let ply = moves.len();
        // The player moves on their turn, sometimes with a double click.
        if ply % 2 == 0 && ply < SCRIPT.len() && waited_on != Some(ply) {
            let uci = SCRIPT[ply];
            *run.tries.entry(uci).or_default() += 1;
            let call = || core.call("playOnline", vec![json!(GAME), json!(uci)]);
            let outcomes = if rng.chance(15) {
                let (first, second) = futures_util::future::join(call(), call()).await;
                vec![first, second]
            } else {
                vec![call().await]
            };
            for outcome in outcomes {
                run.outcomes
                    .push((uci, outcome.map(|_| ()).map_err(|cause| cause.message)));
            }
            waited_on = Some(ply);
        }
        tokio::time::sleep(Duration::from_millis(50 + rng.below(400) as u64)).await;
        // A try that failed on a board that still shows the same position a while later may go
        // again: the player cannot tell a lost answer from a move that never arrived. One that
        // succeeded waits for the board.
        let failed = run
            .outcomes
            .iter()
            .rev()
            .take_while(|(uci, _)| SCRIPT.get(ply) == Some(uci))
            .all(|(_, outcome)| outcome.is_err());
        if waited_on == Some(ply) && failed && board(&profile).0.len() == ply && rng.chance(5) {
            waited_on = None;
        }
        // Now and then the player leaves the game, and comes back to it.
        if rng.chance(2) {
            run.left += 1;
            core.call("cancelOnline", vec![]).await.unwrap();
            // A game left on the board is still played: help stays locked while it is away.
            assert_help_locked(&core, &sim, &run).await;
            tokio::time::sleep(Duration::from_millis(rng.below(5_000) as u64)).await;
            assert_help_locked(&core, &sim, &run).await;
            if !resume(&profile, &sim, started).await {
                run.ended_away = true;
                break;
            }
            waited_on = None;
        }
    }
    (profile, sim, run)
}

/// The seeded game, start to finish, for one seed.
fn simulate(seed: u64, rng: &mut Rng) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    runtime.block_on(async {
        let started = tokio::time::Instant::now();
        let (profile, sim, run) = play(seed, rng).await;
        let context = || format!("faults {:?}, run {run:?}", sim.faults());
        if kchess_host::env::var_os("SIM_TRACE").is_some() {
            eprintln!(
                "{} requests, {:?} at {:?}, unanswered {:?}, {}",
                sim.seen().len(),
                sim.moves(),
                tokio::time::Instant::now() - started,
                sim.unknown(),
                context()
            );
        }

        // Lichess's game and the reported board are the same game.
        assert!(sim.over(), "{}", context());
        // The board comes to show the whole game, its last move too, unless the player had left.
        let over = tokio::time::Instant::now();
        while !run.ended_away && board(&profile).0 != sim.played() {
            assert!(
                over.elapsed() < Duration::from_secs(120),
                "the board stayed at {:?} after the game ended: {}",
                board(&profile).0,
                context()
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        // Each move went to Lichess at most once a try: neither a lost or failed answer nor a
        // double click sent it again.
        for uci in SCRIPT {
            let sent = sim
                .moves()
                .iter()
                .filter(|(sent, _, _)| sent == uci)
                .count();
            let tries = run.tries.get(uci).copied().unwrap_or(0);
            assert!(
                sent <= tries,
                "{uci} sent {sent} times in {tries} tries: {}",
                context()
            );
        }
        // A move Lichess refused was a later try of the player's whose first was played: never
        // a copy the core sent of a single try.
        for (uci, ply, fate) in sim.moves() {
            if fate == MoveFate::Refused {
                let tries = run.tries.get(uci.as_str()).copied().unwrap_or(0);
                assert!(
                    tries > 1,
                    "{uci} refused at ply {ply} though the player tried it once: {}",
                    context()
                );
            }
        }

        // Help comes back once the game is over.
        loop {
            let assistance = profile.core.call("assistanceStatus", vec![]).await.unwrap();
            if assistance == json!("allowed") {
                break;
            }
            assert!(
                over.elapsed() < Duration::from_secs(120),
                "help still {assistance} after the game ended: {}",
                context()
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        profile.core.close().await;
    });
}

#[test]
fn random_live_games_converge_and_never_resend_a_move() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
