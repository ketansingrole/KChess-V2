use std::sync::Arc;
use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};

use super::{assert_help_returns, board, check_live, open, paused, play_live, settles, tracing};
use crate::lichess_sim::{BULK_SCRIPT, SimLichess};

const ATTEMPTS_BEFORE_STUCK: usize = 200;

fn read_ongoing_games_on_change(profile: &crate::signed_in::Profile) -> AbortOnDrop {
    let (core, host) = (Arc::clone(&profile.core), Arc::clone(&profile.host));
    AbortOnDrop(tokio::spawn(async move {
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

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn in_alices_ongoing_games(core: &kchess_core::Core, id: &str) -> bool {
    let Ok(games) = core.call("ongoingGames", vec![]).await else {
        return false;
    };
    games.as_array().is_some_and(|games| {
        games
            .iter()
            .any(|game| game["gameId"] == json!(id) && game["account"] == json!("Alice"))
    })
}

async fn alices_pairings_asked_until_listed(core: &kchess_core::Core) -> Vec<Value> {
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
        let _checks = read_ongoing_games_on_change(&profile);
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
        let pair_in = (rng.chance(50)).then(|| rng.below(120_000) as i64);
        let clocks_in = (rng.chance(30)).then(|| rng.below(60_000) as i64);
        let mut scheduled: Option<Value> = None;
        for _ in 0..ATTEMPTS_BEFORE_STUCK {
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
                Err(cause) if cause.message.starts_with("Lichess may have scheduled") => {
                    let listed = alices_pairings_asked_until_listed(core).await;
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
        let made: Vec<String> = sim.bulks().iter().map(|bulk| bulk.id.clone()).collect();
        assert_eq!(made, vec![id.clone()], "{}", context(&steps));
        let mut cancelled = false;
        if pair_in.is_some() && rng.chance(30) {
            tokio::time::sleep(Duration::from_millis(rng.below(30_000) as u64)).await;
            for _ in 0..ATTEMPTS_BEFORE_STUCK {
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
            let cancel_landed_though_its_answer_was_lost = bulk().cancelled;
            if !cancel_landed_though_its_answer_was_lost {
                if rng.chance(30) {
                    let answer = core
                        .call("startBulkPairingClocks", vec![json!("Alice"), json!(id)])
                        .await;
                    steps.push(format!("start clocks: {answer:?}"));
                }
                for game in bulk().games {
                    let mut opens = Vec::new();
                    settles(
                        || format!("{game} never reached the board: {}", context(&steps)),
                        async || {
                            if board(&profile, &game).1 == "started" {
                                return true;
                            }
                            if rng.chance(10) && in_alices_ongoing_games(core, &game).await {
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

#[test]
fn random_bulk_pairings_bring_every_game_to_the_board() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
