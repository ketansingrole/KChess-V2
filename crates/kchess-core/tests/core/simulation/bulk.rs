//! A bulk pairing, scheduled to its games: Alice, with Bob connected too, pairs herself with him,
//! now or in a while, and schedules it again after a failure as a person would; now and then she
//! cancels it before its time, or starts its clocks once it is paired. The app keeps Alice's event
//! stream open for her challenges or not, and Bob's account is followed as every connected one is.
//!
//! After every seed: Lichess holds the one pairing she meant, never a second one made by a
//! schedule sent again after its answer was lost; a cancel that succeeded made no game; every game
//! the pairing made reached the board on its own and was played to its end, each checked as
//! `live` checks a game; and help came back.

use std::sync::Arc;
use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};

use super::{assert_help_returns, board, check_live, open, paused, play_live, settles, tracing};
use crate::lichess_sim::{BULK_SCRIPT, SimLichess};

/// How many attempts at one action a person makes before the run counts as stuck.
const TRIES: usize = 200;

/// What the app does when the core says the games in progress changed: it reads them, which
/// checks every account. Stopped when dropped.
fn check_on_change(profile: &crate::signed_in::Profile) -> Stop {
    let (core, host) = (Arc::clone(&profile.core), Arc::clone(&profile.host));
    Stop(tokio::spawn(async move {
        let mut seen = 0;
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let changes = host
                .events
                .lock()
                .unwrap()
                .iter()
                .filter(|(name, _)| name == "online:ongoing-changed")
                .count();
            if changes > seen {
                seen = changes;
                core.call("ongoingGames", vec![]).await.ok();
            }
        }
    }))
}

/// A task stopped when this is dropped.
struct Stop(tokio::task::JoinHandle<()>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Whether game `id` is listed with Alice's games in progress.
async fn listed(core: &kchess_core::Core, id: &str) -> bool {
    let Ok(games) = core.call("ongoingGames", vec![]).await else {
        return false;
    };
    games.as_array().is_some_and(|games| {
        games
            .iter()
            .any(|game| game["gameId"] == json!(id) && game["account"] == json!("Alice"))
    })
}

/// Alice's pairings as the core lists them, asked again while the listing fails.
async fn listing(core: &kchess_core::Core) -> Vec<Value> {
    loop {
        if let Ok(listed) = core.call("bulkPairings", vec![json!("Alice")]).await
            && let Some(listed) = listed.as_array()
        {
            return listed.clone();
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let sim = SimLichess::new(seed);
        let profile = open(&sim);
        profile.connect("Bob", "lip_bob");
        let core = &profile.core;
        let _checks = check_on_change(&profile);
        let mut steps: Vec<String> = Vec::new();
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
        steps.push(format!("challenges wanted: {challenges_wanted}"));
        // Now, or in up to two minutes; the clocks start as the players move, or at a time.
        let pair_in = (rng.chance(50)).then(|| rng.below(120_000) as i64);
        let clocks_in = (rng.chance(30)).then(|| rng.below(60_000) as i64);
        let mut scheduled: Option<Value> = None;
        for _ in 0..TRIES {
            // The form reads the time again on each try, as the app's does.
            let now = sim.wall_ms();
            let pair_at = pair_in.map(|wait| now + wait);
            let mut pairing = json!({
                "pairs": [{ "white": "Alice", "black": "Bob" }],
                "clock": { "limit": 600, "increment": 0 },
                "rated": false,
                "variant": "standard",
                "message": "{noMessage}",
            });
            if let Some(at) = pair_at {
                pairing["pairAt"] = json!(at);
            }
            if let Some(wait) = clocks_in {
                pairing["startClocksAt"] = json!(pair_at.unwrap_or(now) + wait);
            }
            let created = core
                .call("createBulkPairing", vec![json!("Alice"), pairing])
                .await;
            steps.push(format!("schedule: {created:?}"));
            match created {
                Ok(bulk) => {
                    scheduled = Some(bulk);
                    break;
                }
                // Told to, they look at the list, which the page reads again after a failure,
                // and take a pairing of the two of them there as theirs.
                Err(cause) if cause.message.starts_with("Lichess may have scheduled") => {
                    let listed = listing(core).await;
                    steps.push(format!("listed: {listed:?}"));
                    if let Some(bulk) = listed.into_iter().next() {
                        scheduled = Some(bulk);
                        break;
                    }
                }
                Err(_) => {}
            }
            tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
        }
        let context = |steps: &Vec<String>| {
            format!(
                "faults {:?}, bulks {:?}, steps {steps:?}, Lichess was last asked {:?}",
                sim.faults(),
                sim.bulks(),
                sim.seen().iter().rev().take(10).collect::<Vec<_>>()
            )
        };
        let scheduled = scheduled.unwrap_or_else(|| panic!("never scheduled: {}", context(&steps)));
        let id = scheduled["id"].as_str().expect("its id").to_string();
        // The one pairing she meant: a schedule sent again after a lost answer made none more.
        let made: Vec<String> = sim.bulks().iter().map(|bulk| bulk.id.clone()).collect();
        assert_eq!(made, vec![id.clone()], "{}", context(&steps));
        // Cancelled before its time, again after a failure, until it is or Lichess says it is
        // paired already.
        let mut cancelled = false;
        if pair_in.is_some() && rng.chance(30) {
            tokio::time::sleep(Duration::from_millis(rng.below(30_000) as u64)).await;
            for _ in 0..TRIES {
                let answer = core
                    .call("cancelBulkPairing", vec![json!("Alice"), json!(id)])
                    .await;
                steps.push(format!("cancel: {answer:?}"));
                match answer {
                    Ok(Value::Bool(true)) => {
                        cancelled = true;
                        break;
                    }
                    Err(cause) if cause.kind == Some(kchess_contracts::ErrorKind::NotFound) => {
                        break;
                    }
                    _ => {}
                }
                tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
            }
        }
        let bulk = || {
            sim.bulks()
                .into_iter()
                .find(|bulk| bulk.id == id)
                .expect("the pairing")
        };
        if cancelled {
            // Long past its time, it made no game.
            tokio::time::sleep(Duration::from_secs(150)).await;
            assert!(
                bulk().cancelled && bulk().paired_at.is_none(),
                "a cancel that succeeded left the pairing on: {}",
                context(&steps)
            );
            assert!(
                bulk().games.iter().all(|game| !sim.has_game(game)),
                "{}",
                context(&steps)
            );
        } else {
            settles(
                || format!("never paired: {}", context(&steps)),
                async || bulk().paired_at.is_some() || bulk().cancelled,
            )
            .await;
            // A cancel whose answer was lost may have landed all the same.
            if !bulk().cancelled {
                if rng.chance(30) {
                    let answer = core
                        .call("startBulkPairingClocks", vec![json!("Alice"), json!(id)])
                        .await;
                    steps.push(format!("start clocks: {answer:?}"));
                }
                for game in bulk().games {
                    // On the board by itself when Alice's own stream is open (she takes
                    // challenges), else listed with her games in progress, where she opens it.
                    let mut opens = Vec::new();
                    settles(
                        || format!("{game} never reached the board: {}", context(&steps)),
                        async || {
                            if board(&profile, &game).1 == "started" {
                                return true;
                            }
                            if rng.chance(10) && listed(core, &game).await {
                                let args = vec![json!("Alice"), json!(game)];
                                let opened = core.call("openGame", args).await;
                                opens.push(format!("open {game}: {opened:?}"));
                            }
                            false
                        },
                    )
                    .await;
                    steps.extend(opens);
                    let live = play_live(&profile, &sim, &game, &BULK_SCRIPT, rng).await;
                    check_live(&profile, &sim, &game, &BULK_SCRIPT, &live).await;
                    steps.push(format!("played {game}: {live:?}"));
                }
            }
        }
        if tracing() {
            eprintln!(
                "{} requests, unanswered {:?}, {}",
                sim.seen().len(),
                sim.unknown(),
                context(&steps)
            );
        }
        assert_help_returns(core, &|| context(&steps)).await;
        core.close().await;
    });
}

/// Each fix fails within the first hundred seeds when taken out: 1 finds a second pairing made
/// by scheduling again after the answer was lost (`Lichess::settle_schedule`), and 37 help locked
/// after a game left and resumed, Bob's account left unchecked though his stream was open
/// (`State::others_watched`).
#[test]
fn random_bulk_pairings_bring_every_game_to_the_board() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
