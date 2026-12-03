//! A simul, from taking players to its end, watched: the player keeps the Simuls list open,
//! reading it again now and then, and once the simul runs opens the host's game from it, as the
//! list's button does (`watch`). The host plays every board in turn and the opponents reply by
//! themselves; the player follows a board until it ends, again after the feed drops or fails as
//! its Retry would, and now and then opens the host's next board from the list before that.
//!
//! After every seed: the list said what Lichess had (taking players, then running with the
//! board the host sits at, then gone once it finished); every position a watch showed was the
//! watched game's, never going back within a watch, and none of an earlier watch came after a
//! later one began; a watch never fell behind its game for long without saying its feed ended or
//! failed; and a watch that ended without a message ended on its game's last position, with its
//! winner.

use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{open, paused, settles, tracing};
use crate::lichess_sim::{SimLichess, SimulBoard};

const SIMUL: &str = "Simul123";
/// What a feed silent past its deadline says.
const STALLED: &str = "Lichess stream stalled. Reconnecting…";
/// The Scholar's mate, the host's win, and the Fool's mate, his loss.
const SCHOLAR: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
const FOOL: [&str; 4] = ["f2f3", "e7e5", "g2g4", "d8h4"];
/// The longest the simul may run, on the paused clock.
const LONGEST: Duration = Duration::from_secs(60 * 60);
/// How long a watch may show an older position than its game's, past the feed's idle deadline,
/// before it counts as stuck.
const BEHIND: Duration = Duration::from_secs(90);

/// The placement and side to move of a frame's position.
fn position(fen: &str) -> String {
    fen.split_whitespace().take(2).collect::<Vec<_>>().join(" ")
}

/// One watch: what it showed and how it ended.
#[derive(Debug, Default)]
struct Watch {
    session: u64,
    game: String,
    /// The plies of the positions it showed, in order.
    plies: Vec<usize>,
    last: Option<Value>,
    /// The core reported it: an earlier watch's frames come no more.
    began: bool,
    /// Its phase and message once it ended or failed.
    end: Option<(String, Option<String>)>,
}

/// What the player did, printed when a check fails.
#[derive(Debug, Default)]
struct Run {
    steps: Vec<String>,
}

/// The events not read yet: `seen` is how many were read before.
fn new_events(profile: &crate::signed_in::Profile, seen: &mut usize) -> Vec<(String, Value)> {
    let events = profile.events();
    let fresh = events[*seen..].to_vec();
    *seen = events.len();
    fresh
}

/// Reads what the core reported of `watch` (and of any other watch), checking each frame.
fn follow(
    events: &[(String, Value)],
    watch: &mut Watch,
    boards: &[SimulBoard],
    ended_sessions: &[u64],
    context: &dyn Fn() -> String,
) {
    for (name, payload) in events {
        let session = payload["session"].as_u64().unwrap_or_default();
        if session == watch.session {
            watch.began = true;
        } else {
            // One sent before this watch began may still be read after it.
            assert!(
                !(name == "watch:frame" && watch.began && ended_sessions.contains(&session)),
                "a frame of an earlier watch came after a later one began: {payload}, {}",
                context()
            );
            continue;
        }
        match name.as_str() {
            "watch:frame" => {
                assert_eq!(payload["gameId"], json!(watch.game), "{}", context());
                let board = boards
                    .iter()
                    .find(|board| board.id == watch.game)
                    .expect("a board");
                let shown = position(payload["fen"].as_str().unwrap_or_default());
                let ply = board
                    .positions
                    .iter()
                    .position(|known| *known == shown)
                    .unwrap_or_else(|| {
                        panic!("a position the game never had: {shown}, {}", context())
                    });
                assert!(
                    ply <= board.played,
                    "a position the game had not reached: {shown}, {}",
                    context()
                );
                assert!(
                    watch.plies.last().is_none_or(|last| *last <= ply),
                    "the watch went back to ply {ply} from {:?}: {}",
                    watch.plies.last(),
                    context()
                );
                watch.plies.push(ply);
                watch.last = Some(payload.clone());
            }
            "watch:state" => {
                let phase = payload["phase"].as_str().unwrap_or_default().to_string();
                if phase == "ended" || phase == "error" {
                    let message = payload["message"].as_str().map(str::to_string);
                    watch.end = Some((phase, message));
                }
            }
            _ => {}
        }
    }
}

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let started = Instant::now();
        let boards = 2 + rng.below(4);
        let scripts = (0..boards)
            .map(|_| {
                if rng.chance(30) {
                    FOOL.to_vec()
                } else {
                    SCHOLAR.to_vec()
                }
            })
            .collect();
        let taking = Duration::from_secs(10 + rng.below(50) as u64);
        let sim = SimLichess::new(seed).with_simul(SIMUL, "Simone", taking, scripts);
        let profile = open(&sim);
        let core = &profile.core;
        let mut run = Run::default();
        let mut seen = 0;
        let mut ended_sessions: Vec<u64> = Vec::new();
        let mut watch: Option<Watch> = None;
        let mut behind_since: Option<Instant> = None;
        let mut gone = false;
        let mut next_listing = Instant::now();
        loop {
            let context = |run: &Run, watch: &Option<Watch>| {
                format!(
                    "faults {:?}, simul {:?}, boards {:?}, watch {watch:?}, run {run:?}, \
                     Lichess was last asked {:?}",
                    sim.faults(),
                    sim.simul_state(),
                    sim.simul_boards(),
                    sim.seen().iter().rev().take(10).collect::<Vec<_>>()
                )
            };
            assert!(
                started.elapsed() < LONGEST,
                "the simul never ended: {}",
                context(&run, &watch)
            );
            // The list, read again now and then; a failed read is read again later.
            if Instant::now() >= next_listing {
                next_listing =
                    Instant::now() + Duration::from_millis(2_000 + rng.below(8_000) as u64);
                let before = sim.simul_state();
                let listed = core.call("currentSimuls", vec![]).await;
                let after = sim.simul_state();
                if let Ok(listed) = &listed {
                    let ours = listed
                        .as_array()
                        .and_then(|list| list.iter().find(|simul| simul["id"] == json!(SIMUL)))
                        .cloned();
                    run.steps.push(format!("listed: {ours:?}"));
                    match &ours {
                        None => {
                            // Gone only once it finished.
                            assert!(
                                after.1,
                                "the simul was not listed: {}",
                                context(&run, &watch)
                            );
                            gone = true;
                        }
                        Some(simul) if simul["running"] == json!(true) => {
                            assert!(
                                after.0 && !before.1,
                                "listed as running while it was not: {}",
                                context(&run, &watch)
                            );
                            let host_game = simul["hostGame"].as_str();
                            assert!(
                                host_game.is_some_and(|game| sim
                                    .simul_boards()
                                    .iter()
                                    .any(|board| board.id == game)),
                                "a running simul's host game is not one of its boards: {}",
                                context(&run, &watch)
                            );
                            // Watched from the list, or the host's next board opened.
                            let open_it = match &watch {
                                None => true,
                                Some(current) => current.end.is_some() || rng.chance(10),
                            };
                            let game = host_game.expect("a game").to_string();
                            let already = watch.as_ref().is_some_and(|current| {
                                current.game == game && current.end.is_none()
                            });
                            if open_it && !already {
                                let session = core
                                    .call("watch", vec![json!({ "gameId": game })])
                                    .await
                                    .expect("a session")
                                    .as_u64()
                                    .expect("a number");
                                run.steps.push(format!("watch {game}: session {session}"));
                                if let Some(previous) = watch.take() {
                                    ended_sessions.push(previous.session);
                                }
                                watch = Some(Watch {
                                    session,
                                    game,
                                    ..Watch::default()
                                });
                                behind_since = None;
                            }
                        }
                        Some(simul) => {
                            // Taking players: no game yet, and the applicants Lichess counted.
                            assert!(
                                !before.0,
                                "listed as taking players after it started: {}",
                                context(&run, &watch)
                            );
                            assert!(
                                simul["hostGame"].is_null(),
                                "a simul taking players has a host game: {}",
                                context(&run, &watch)
                            );
                            let applicants = simul["applicants"].as_u64().unwrap_or_default();
                            assert!(
                                (before.2 as u64..=after.2 as u64).contains(&applicants),
                                "listed {applicants} waiting while Lichess had {before:?} to \
                                 {after:?}: {}",
                                context(&run, &watch)
                            );
                        }
                    }
                }
            }
            let boards = sim.simul_boards();
            let events = new_events(&profile, &mut seen);
            if let Some(current) = watch.as_mut() {
                follow(&events, current, &boards, &ended_sessions, &|| {
                    format!("{:?} {:?}", sim.faults(), sim.simul_boards())
                });
                let board = boards
                    .iter()
                    .find(|board| board.id == current.game)
                    .expect("the board");
                match current.end.clone() {
                    // Over: the last position, with its winner.
                    Some((phase, None)) if phase == "ended" => {
                        let last = current.last.clone().unwrap_or_default();
                        assert!(
                            board.over,
                            "the watch ended while its game was on: {}",
                            context(&run, &watch)
                        );
                        assert_eq!(
                            position(last["fen"].as_str().unwrap_or_default()),
                            board.positions[board.played],
                            "the watch ended before the last position: {}",
                            context(&run, &watch)
                        );
                        assert_eq!(last["finished"], json!(true), "{}", context(&run, &watch));
                        assert_eq!(
                            last["winner"].as_str(),
                            board.winner,
                            "{}",
                            context(&run, &watch)
                        );
                        if let Some(done) = watch.take() {
                            run.steps
                                .push(format!("watched {}: {:?}", done.game, done.plies));
                            ended_sessions.push(done.session);
                        }
                    }
                    // The feed dropped or failed: Retry, a moment later. A quiet game is no
                    // failure: its stream says nothing while a player thinks.
                    Some(end) => {
                        let stalled = Some(STALLED.to_string());
                        let quiet_board = end.1 == stalled && !sim.stream_fell_silent();
                        assert!(
                            !quiet_board,
                            "the watch failed while its game was quiet: {}",
                            context(&run, &watch)
                        );
                        run.steps.push(format!("{}: {end:?}", current.game));
                        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64))
                            .await;
                        let game = current.game.clone();
                        let session = core
                            .call("watch", vec![json!({ "gameId": game })])
                            .await
                            .expect("a session")
                            .as_u64()
                            .expect("a number");
                        run.steps.push(format!("retry {game}: session {session}"));
                        ended_sessions.push(current.session);
                        watch = Some(Watch {
                            session,
                            game,
                            ..Watch::default()
                        });
                        behind_since = None;
                    }
                    None => {
                        // Behind its game: for a while at most, until the feed's deadline says
                        // so.
                        let shown = current.plies.last().copied();
                        if shown.is_some_and(|ply| ply == board.played) {
                            behind_since = None;
                        } else {
                            let since = *behind_since.get_or_insert_with(Instant::now);
                            assert!(
                                since.elapsed() < BEHIND,
                                "the watch fell behind its game for good: {}",
                                context(&run, &watch)
                            );
                        }
                    }
                }
            }
            let (_, finished, _) = sim.simul_state();
            if finished && watch.is_none() && gone {
                break;
            }
            // Once it finished, the player leaves the list to say it is gone.
            if finished && watch.is_none() {
                next_listing = next_listing.min(Instant::now() + Duration::from_secs(2));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        if tracing() {
            eprintln!(
                "{} requests, at {:?}, unanswered {:?}, run {run:?}",
                sim.seen().len(),
                Instant::now() - started,
                sim.unknown()
            );
        }
        settles(
            || "the list never answered".to_string(),
            async || core.call("currentSimuls", vec![]).await.is_ok(),
        )
        .await;
        core.close().await;
    });
}

/// Seed 0 fails when a watched game's stream, silent while a player thinks, ends the watch at its
/// read's deadline instead of asking again (`Inner::follow_game`).
#[test]
fn random_simuls_are_watched_to_the_end() {
    random::check(100, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
