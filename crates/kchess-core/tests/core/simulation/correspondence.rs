use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::json;
use tokio::time::Instant;

use super::{board, open, paused, tracing};
use crate::lichess_sim::{SimLichess, Speed};

const GAME: &str = "Corr1234";
const SCRIPT: [&str; 15] = [
    "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "f1c4", "b8c6",
    "d1h5", "g8f6", "h5f7",
];
const DEADLINE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug)]
struct Reply {
    from_board: bool,
    plies: usize,
    uci: &'static str,
    from: Instant,
    until: Instant,
    outcome: Result<(), String>,
}

async fn notified_fen(profile: &crate::signed_in::Profile) -> Option<String> {
    let games = profile.core.call("ongoingGames", vec![]).await.ok()?;
    let game = games
        .as_array()?
        .iter()
        .find(|game| game["gameId"] == json!(GAME) && game["isMyTurn"] == json!(true))?;
    let placement = game["fen"].as_str()?.split_whitespace().next()?;
    Some(format!("{placement} w KQkq - 0 1"))
}

fn typing_time(rng: &mut Rng) -> Duration {
    let millis = if rng.chance(40) {
        rng.below(300_000)
    } else {
        rng.below(5_000)
    };
    Duration::from_millis(millis as u64)
}

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let started = Instant::now();
        let sim = SimLichess::new(seed).with_game(GAME, Speed::Correspondence, SCRIPT.to_vec());
        let profile = open(&sim);
        let core = &profile.core;
        let mut replies: Vec<Reply> = Vec::new();
        let mut on_board = false;
        while !sim.over(GAME) {
            assert!(
                started.elapsed() < DEADLINE,
                "the game never ended: Lichess has {:?}, faults {:?}, replies {replies:?}",
                sim.played(GAME),
                sim.faults(),
            );
            if !on_board && rng.chance(3) {
                on_board = core
                    .call("openGame", vec![json!("Alice"), json!(GAME)])
                    .await
                    .is_ok();
            }
            let (moves, status) = board(&profile, GAME);
            if on_board && status == "started" && moves.len().is_multiple_of(2) && rng.chance(30) {
                let plies = moves.len();
                let uci = SCRIPT[plies];
                let from = Instant::now();
                let outcome = core
                    .call("playOnline", vec![json!(GAME), json!(uci)])
                    .await
                    .map(|_| ())
                    .map_err(|cause| cause.message);
                replies.push(Reply {
                    from_board: true,
                    plies,
                    uci,
                    from,
                    until: Instant::now(),
                    outcome,
                });
            } else if let Some(fen) = notified_fen(&profile).await {
                let turn = core
                    .call(
                        "correspondenceTurn",
                        vec![json!("Alice"), json!(GAME), json!(fen)],
                    )
                    .await;
                if let Some(plies) = turn.ok().and_then(|plies| plies.as_u64()) {
                    let plies = plies as usize;
                    tokio::time::sleep(typing_time(rng)).await;
                    let uci = SCRIPT[plies];
                    let from = Instant::now();
                    let outcome = core
                        .call(
                            "playCorrespondence",
                            vec![
                                json!("Alice"),
                                json!(GAME),
                                json!(fen),
                                json!(plies),
                                json!(uci),
                            ],
                        )
                        .await
                        .map(|_| ())
                        .map_err(|cause| cause.message);
                    replies.push(Reply {
                        from_board: false,
                        plies,
                        uci,
                        from,
                        until: Instant::now(),
                        outcome,
                    });
                }
            }
            tokio::time::sleep(Duration::from_millis(1_000 + rng.below(14_000) as u64)).await;
        }
        let phone = sim.phone_moves();
        let sent = sim.moves();
        let context = || {
            format!(
                "faults {:?}, phone {phone:?}, sent {sent:?}, replies {replies:?}",
                sim.faults()
            )
        };
        if tracing() {
            eprintln!(
                "{} requests, at {:?}, unanswered {:?}, {}",
                sim.seen().len(),
                Instant::now() - started,
                sim.unknown(),
                context()
            );
        }
        for move_sent in &sent {
            let reply = replies
                .iter()
                .find(|reply| reply.from <= move_sent.at && move_sent.at <= reply.until)
                .unwrap_or_else(|| panic!("{move_sent:?} sent outside a reply: {}", context()));
            let raced = phone
                .iter()
                .any(|(_, _, at)| reply.from <= *at && *at <= move_sent.at);
            assert!(
                move_sent.ply == reply.plies || raced || reply.from_board,
                "{} for turn {} reached Lichess at turn {}: {}",
                reply.uci,
                reply.plies,
                move_sent.ply,
                context()
            );
        }
        for reply in &replies {
            let count = sent
                .iter()
                .filter(|sent| reply.from <= sent.at && sent.at <= reply.until)
                .count();
            assert!(count <= 1, "{reply:?} sent {count} times: {}", context());
            assert!(
                reply.outcome.is_err() || count == 1,
                "{reply:?} succeeded but never reached Lichess: {}",
                context()
            );
        }
        profile.core.close().await;
    });
}

#[test]
fn random_correspondence_replies_land_on_their_turn() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
