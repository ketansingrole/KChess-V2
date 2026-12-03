//! Seeded simulations of Lichess play: the real core plays against Lichess in memory
//! (`lichess_sim`) on the paused clock, on a network the seed makes slow, lossy or both, while a
//! player acts on what the core reports, as a person would. Each seed is a different
//! interleaving of answers, Bob's moves, split lines, dropped and silent streams, and lost, failed
//! and throttled moves; a run takes a few milliseconds. `SEED=<n>` replays one run exactly,
//! `ITERATIONS=<n>` tries more and `SIM_TRACE=1` prints what each run did.
//!
//! - `live`: a real-time game, start to finish, with double clicks, retries and absences.
//! - `correspondence`: replies typed into notifications, some gone stale while Alice's phone
//!   played, in a game that comes back to the same position.
//! - `chat`: a game's chat, real-time or by correspondence, as the app's online game shows it
//!   while the game is played, its stream dropping and coming back.
//! - `challenges`: challenges sent, withdrawn and abandoned; challenges received, accepted,
//!   declined and withdrawn by Bob; and the games they start, correspondence ones too.
//! - `tournaments`: an arena, a team battle, a team's arena or a Swiss event (its team joined
//!   first when Alice is not in it) joined, paused and joined again, each pairing played on the
//!   board.
//! - `bulk`: a bulk pairing between Alice and Bob, scheduled, sometimes cancelled, its games
//!   played on the board.
//! - `teams`: Bob joins an open team and asks to join Alice's, which she reviews; she messages her
//!   team; every team page read back as Lichess has it.
//! - `simuls`: a simul listed while it takes players and runs, its host's boards watched to
//!   their ends.
//! - `tv`: a TV channel watched with the featured game's spectators' chat, as the Watch page
//!   reads it, through long thinks and the channel moving on.

mod bulk;
mod challenges;
mod chat;
mod correspondence;
mod live;
mod simuls;
mod teams;
mod tournaments;
mod tv;

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::lichess_sim::{self, MoveFate, SimLichess};
use crate::signed_in::{self, Profile};
use kchess_core::Core;
use serde_json::{Value, json};
use tokio::time::Instant;

/// The longest a game may take, on the paused clock, before the board counts as stuck.
const DEADLINE: Duration = Duration::from_secs(30 * 60);
/// How long a settled state may take to show, on the paused clock.
const SETTLE: Duration = Duration::from_secs(120);

/// Runs `body` on a fresh runtime whose clock is paused.
fn paused<F: Future<Output = ()>>(body: F) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(body);
}

/// The core with Alice signed in, on `sim`.
fn open(sim: &SimLichess) -> Profile {
    signed_in::open_simulated(
        lichess_sim::ORIGIN,
        Arc::new(sim.clone()) as Arc<dyn kchess_core::net::Transport>,
    )
}

/// Whether `SIM_TRACE` asks for each run to be printed.
fn tracing() -> bool {
    kchess_host::env::var_os("SIM_TRACE").is_some()
}

/// Waits until `done` holds, on the paused clock, failing with `what` after `SETTLE`.
async fn settles(what: impl Fn() -> String, mut done: impl AsyncFnMut() -> bool) {
    let since = Instant::now();
    while !done().await {
        assert!(since.elapsed() < SETTLE, "{}", what());
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Game `id`'s board as the core last reported it: its moves, and its status. A finish the event
/// stream reports ends the game as the app's online game reads it (`kchess_domain::online_game`),
/// even before the game's own stream says so.
fn board(profile: &Profile, id: &str) -> (Vec<String>, String) {
    let mut finished: Option<String> = None;
    for (name, event) in profile.events().into_iter().rev() {
        if name != "online:event" {
            continue;
        }
        if event["type"] == json!("gameFinish") && event["game"]["gameId"] == json!(id) {
            let status = event["game"]["status"]["name"]
                .as_str()
                .unwrap_or("finished");
            finished.get_or_insert_with(|| status.to_string());
            continue;
        }
        if event["id"] != json!(id) {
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

/// Whether another game came to the board after game `id`'s last state: in an arena the next
/// pairing takes the board as soon as it starts, and the game before it shows no more.
fn replaced(profile: &Profile, id: &str) -> bool {
    let events = profile.events();
    let ours = |event: &Value| {
        event["id"] == json!(id) && matches!(event["type"].as_str(), Some("gameFull" | "gameState"))
    };
    let Some(last) = events
        .iter()
        .rposition(|(name, event)| name == "online:event" && ours(event))
    else {
        return false;
    };
    events[last..].iter().any(|(name, event)| {
        name == "online:event" && event["type"] == json!("gameFull") && event["id"] != json!(id)
    })
}

/// Help is not lent while one of Lichess's real-time games is on. Lichess's games, not the board,
/// say whether one is on: the board may lag a game already over. A game is over for good once it
/// is, so one still on after the answer was on throughout.
async fn assert_help_locked(core: &Core, sim: &SimLichess, context: &dyn Fn() -> String) {
    let assistance = core.call("assistanceStatus", vec![]).await.unwrap();
    let live = sim.live_games();
    assert!(
        live.is_empty() || assistance != json!("allowed"),
        "help was lent while {live:?} was on: {}",
        context()
    );
}

/// Help comes back once no real-time game is on.
async fn assert_help_returns(core: &Core, context: &dyn Fn() -> String) {
    let last = std::cell::RefCell::new(Value::Null);
    settles(
        || {
            format!(
                "help still {} after the games ended: {}",
                last.borrow(),
                context()
            )
        },
        async || {
            let status = core.call("assistanceStatus", vec![]).await.unwrap();
            let allowed = status == json!("allowed");
            *last.borrow_mut() = status;
            allowed
        },
    )
    .await;
}

/// What the player did in one live game, printed when a check fails.
#[derive(Debug, Default)]
struct Live {
    /// How often the player tried each move: a double click is one try of two calls.
    tries: BTreeMap<&'static str, usize>,
    /// Each call's outcome, with the move it was for.
    outcomes: Vec<(&'static str, Result<(), String>)>,
    /// How often the player left the game and came back.
    left: usize,
    /// The game ended while the player was away: the board never heard.
    ended_away: bool,
}

/// Resumes game `id`, asking again while Lichess is unavailable, as the app's button would:
/// false when Lichess says no game is on, which it says only once the game is over, or brings
/// another game once it is. Resuming plays only real-time games: a correspondence game is opened
/// from the account's games, as the player would.
async fn resume(profile: &Profile, sim: &SimLichess, id: &str, started: Instant) -> bool {
    loop {
        let outcome = if sim.correspondence(id) {
            let opened = profile
                .core
                .call("openGame", vec![json!("Alice"), json!(id)])
                .await;
            match opened {
                Ok(_) => return true,
                Err(_) if sim.over(id) => return false,
                Err(cause) => Err(cause),
            }
        } else {
            profile.core.call("resumeOnline", vec![]).await
        };
        match &outcome {
            Ok(resumed) if resumed["id"] == json!(id) => return true,
            // Over while the player was away, and the next pairing of an arena is on now.
            Ok(resumed) if resumed["id"].is_string() && sim.over(id) => return false,
            Ok(Value::Null) => {
                assert!(sim.over(id), "no game to resume while Lichess has {id} on");
                return false;
            }
            _ => {}
        }
        let logs: Vec<String> = profile.host.logs.lock().unwrap().clone();
        assert!(
            started.elapsed() < DEADLINE,
            "{id} never resumed: {outcome:?}; Lichess was last asked {:?}; the core logged \
             last {:?}",
            sim.seen().iter().rev().take(8).collect::<Vec<_>>(),
            logs.iter().rev().take(8).collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// The player plays white in real-time game `id`, already on the board, until it ends: they move
/// whenever the board the core reports says it is their turn, sometimes with a double click,
/// again after a failed try, and now and then they leave the game and come back to it.
async fn play_live(
    profile: &Profile,
    sim: &SimLichess,
    id: &str,
    script: &[&'static str],
    rng: &mut kchess_testkit::random::Rng,
) -> Live {
    let core = Arc::clone(&profile.core);
    let mut run = Live::default();
    let started = Instant::now();
    // The ply the player last tried a move at, until they may try it again.
    let mut waited_on: Option<usize> = None;
    loop {
        let (moves, status) = board(profile, id);
        // Over: mated, or aborted by a withdrawal of its challenge that landed late.
        if status == "mate" || status == "aborted" {
            break;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "the board of {id} is stuck at {moves:?} ({status}) while Lichess has {:?} \
             (faults {:?}, run {run:?}, unanswered paths {:?})",
            sim.played(id),
            sim.faults(),
            sim.unknown(),
        );
        assert_help_locked(&core, sim, &|| format!("{run:?}")).await;
        let ply = moves.len();
        if ply.is_multiple_of(2) && ply < script.len() && waited_on != Some(ply) {
            let uci = script[ply];
            *run.tries.entry(uci).or_default() += 1;
            let call = || core.call("playOnline", vec![json!(id), json!(uci)]);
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
            .take_while(|(uci, _)| script.get(ply) == Some(uci))
            .all(|(_, outcome)| outcome.is_err());
        if waited_on == Some(ply) && failed && board(profile, id).0.len() == ply && rng.chance(5) {
            waited_on = None;
        }
        if rng.chance(2) {
            run.left += 1;
            core.call("cancelOnline", vec![]).await.unwrap();
            // A game left on the board is still played: help stays locked while it is away.
            assert_help_locked(&core, sim, &|| format!("left: {run:?}")).await;
            tokio::time::sleep(Duration::from_millis(rng.below(5_000) as u64)).await;
            assert_help_locked(&core, sim, &|| format!("away: {run:?}")).await;
            if !resume(profile, sim, id, started).await {
                run.ended_away = true;
                break;
            }
            waited_on = None;
        }
    }
    run
}

/// What must hold once live game `id` is over: Lichess's game and the board are the same game,
/// and no move went to Lichess more often than the player tried it.
async fn check_live(
    profile: &Profile,
    sim: &SimLichess,
    id: &str,
    script: &[&'static str],
    run: &Live,
) {
    let context = || {
        format!(
            "{id}: faults {:?}, run {run:?}, asked {:?}",
            sim.faults(),
            sim.seen()
                .iter()
                .filter(|s| s.path.contains(id))
                .map(|s| (s.method.clone(), s.path.clone(), s.at, s.status))
                .collect::<Vec<_>>()
        )
    };
    assert!(sim.over(id), "{}", context());
    // The board comes to show the whole game, its last move too, unless the player had left or
    // the next game took the board first.
    if !run.ended_away {
        settles(
            || {
                format!(
                    "the board stayed at {:?} after the game ended: {}",
                    board(profile, id).0,
                    context()
                )
            },
            async || board(profile, id).0 == sim.played(id) || replaced(profile, id),
        )
        .await;
    }
    let sent = sim.moves();
    let sent: Vec<_> = sent.iter().filter(|sent| sent.game == id).collect();
    // Each move went to Lichess at most once a try: neither a lost or failed answer nor a
    // double click sent it again.
    for uci in script {
        let count = sent.iter().filter(|sent| sent.uci == *uci).count();
        let tries = run.tries.get(uci).copied().unwrap_or(0);
        assert!(
            count <= tries,
            "{uci} sent {count} times in {tries} tries: {}",
            context()
        );
    }
    // A move Lichess refused was a later try of the player's whose first was played: never a
    // copy the core sent of a single try. An aborted game refuses the moves sent after it ended,
    // and a correspondence game the move Alice's phone played first.
    let phone = sim.phone_moves();
    let phoned = |uci: &str| {
        phone
            .iter()
            .any(|(game, ply, _)| game == id && script.get(*ply) == Some(&uci))
    };
    for sent in sent
        .iter()
        .filter(|sent| !sim.aborted(id) && !phoned(&sent.uci))
    {
        if sent.fate == MoveFate::Refused {
            let tries = run.tries.get(sent.uci.as_str()).copied().unwrap_or(0);
            assert!(
                tries > 1,
                "{} refused at ply {} though the player tried it once: {}",
                sent.uci,
                sent.ply,
                context()
            );
        }
    }
}
