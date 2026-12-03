//! A TV channel watched with its spectators' chat, as the Watch page shows it
//! (`kchess_domain::watch_chat`): the player watches the channel (`watch`) while it features one
//! game after another, each with a gallery talking, sometimes far more than lila keeps; the
//! page reads the featured game's chat (`gameChat`) when the game changes and on its timer,
//! and opens the channel again, as its Retry would, when the feed drops or fails. Lichess sends
//! a watcher no chat line, and its TV feed nothing while a player thinks, sometimes for a minute
//! and more.
//!
//! After every read the page adopts: it shows the chat of the game it shows, never another's;
//! what lila kept of it, in order, no older than when the read was asked for. While a game is
//! watched, the chat is asked for again at least every `EVERY` and a moment, moves or none: it
//! was read only as frames came, so a long think left it stale.

use std::time::Duration;

use kchess_domain::watch_chat::{EVERY, Read, WatchChat};
use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::{open, paused, tracing};
use crate::lichess_sim::{SimLichess, chat};

const CHANNEL: &str = "rapid";
/// The Scholar's mate, the Fool's mate and Légal's mate.
const GAMES: [&[&str]; 3] = [
    &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"],
    &["f2f3", "e7e5", "g2g4", "d8h4"],
    &[
        "e2e4", "e7e5", "g1f3", "d7d6", "f1c4", "c8g4", "b1c3", "g7g6", "f3e5", "g4d1", "c4f7",
        "e8e7", "c3d5",
    ],
];
/// How often the page's timer calls `WatchChat::tick`, in seconds.
const TIMER: f64 = 1.0;
/// How often the player looks, on the paused clock.
const STEP: Duration = Duration::from_millis(250);
/// The longest the channel may run, on the paused clock.
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);

type Lines = Vec<(String, String)>;

/// A read on its way: when it was asked for, and how many lines its game's room had then.
struct Asked {
    read: Read,
    at: f64,
    said: usize,
    answer: JoinHandle<Result<Value, kchess_contracts::CoreError>>,
}

/// The last `chat::KEPT` of `lines`.
fn kept(lines: &[(String, String)]) -> &[(String, String)] {
    &lines[lines.len().saturating_sub(chat::KEPT)..]
}

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let started = Instant::now();
        let now = || (Instant::now() - started).as_secs_f64();
        let sim = SimLichess::new(seed)
            .with_tv(CHANNEL, GAMES.iter().map(|game| game.to_vec()).collect());
        let profile = open(&sim);
        let core = &profile.core;
        let watch = async || {
            core.call("watch", vec![json!({ "channel": CHANNEL })])
                .await
                .expect("a session")
                .as_u64()
                .expect("a number")
        };
        let mut session = watch().await;
        let mut chat = WatchChat::<(String, String)>::default();
        let mut asked: Vec<Asked> = Vec::new();
        let (mut seen, mut timer, mut last_ask) = (0, 0.0, None::<f64>);
        let mut retry_at: Option<f64> = None;
        let mut steps: Vec<String> = Vec::new();
        let mut watched: Vec<String> = Vec::new();
        let context = |steps: &[String], chat: &WatchChat<(String, String)>| {
            format!(
                "faults {:?}, watching {:?}, shown {:?}, Lichess has {:?}, steps {steps:?}",
                sim.faults(),
                chat.game(),
                chat.lines(),
                chat.game().map(|game| sim.tv_chat(game)),
            )
        };
        let ask = |read: Option<Read>, asked: &mut Vec<Asked>, last_ask: &mut Option<f64>| {
            let Some(read) = read else {
                return;
            };
            let core = core.clone();
            let id = read.game.clone();
            *last_ask = Some(now());
            asked.push(Asked {
                said: sim.tv_chat(&read.game).len(),
                at: now(),
                read,
                answer: tokio::spawn(async move { core.call("gameChat", vec![json!(id)]).await }),
            });
        };
        while !(sim.tv_done() && asked.is_empty()) {
            assert!(
                started.elapsed() < LONGEST,
                "the channel never finished: {}",
                context(&steps, &chat)
            );
            let events = profile.events();
            for (name, payload) in &events[seen..] {
                if payload["session"].as_u64() != Some(session) {
                    continue;
                }
                match name.as_str() {
                    "watch:frame" => {
                        let game = payload["gameId"].as_str().unwrap_or_default();
                        if watched.last().map(String::as_str) != Some(game) {
                            watched.push(game.to_string());
                            steps.push(format!("{:.1}: watching {game}", now()));
                        }
                        let finished = payload["finished"] == json!(true);
                        let read = chat.frame(game, finished, now());
                        ask(read, &mut asked, &mut last_ask);
                    }
                    "watch:state" => {
                        let phase = payload["phase"].as_str().unwrap_or_default();
                        if (phase == "ended" || phase == "error") && retry_at.is_none() {
                            steps.push(format!("{:.1}: {phase} {}", now(), payload["message"]));
                            retry_at = Some(now() + 1.0 + rng.below(4_000) as f64 / 1_000.0);
                        }
                    }
                    _ => {}
                }
            }
            seen = events.len();
            if retry_at.is_some_and(|at| now() >= at) && !sim.tv_done() {
                retry_at = None;
                session = watch().await;
                steps.push(format!("{:.1}: retry, session {session}", now()));
            }
            if now() >= timer {
                timer = now() + TIMER;
                let read = chat.tick(now());
                ask(read, &mut asked, &mut last_ask);
            }
            // Its timer has the chat of the game shown read again, moves or none.
            if chat.game().is_some()
                && let Some(at) = last_ask
            {
                assert!(
                    now() - at <= EVERY + TIMER + STEP.as_secs_f64(),
                    "the chat was last asked for at {at:.1}, now {:.1}: {}",
                    now(),
                    context(&steps, &chat)
                );
            }
            let mut waiting = Vec::new();
            for read in asked.drain(..) {
                if !read.answer.is_finished() {
                    waiting.push(read);
                    continue;
                }
                let answer = read.answer.await.expect("the read ran");
                let lines = answer.as_ref().ok().map(|lines| {
                    lines
                        .as_array()
                        .expect("lines")
                        .iter()
                        .map(|line| {
                            let field = |key: &str| line[key].as_str().unwrap_or("").to_string();
                            (field("user"), field("text"))
                        })
                        .collect::<Lines>()
                });
                steps.push(format!(
                    "{:.1}: read of {} asked at {:.1}: {}",
                    now(),
                    read.read.game,
                    read.at,
                    match &answer {
                        Ok(_) => format!("{} lines", lines.as_ref().map_or(0, Vec::len)),
                        Err(cause) => cause.message.clone(),
                    }
                ));
                if !chat.settle(&read.read, lines) {
                    continue;
                }
                // What the page shows: what lila kept of the shown game's chat, as it was when
                // the read was asked for or later.
                let game = chat.game().expect("a game watched");
                assert_eq!(game, read.read.game, "{}", context(&steps, &chat));
                let room = sim.tv_chat(game);
                let fresh =
                    (read.said..=room.len()).any(|said| kept(&room[..said]) == chat.lines());
                assert!(
                    fresh,
                    "the chat shown is not lila's as of the read ({} lines then): {}",
                    read.said,
                    context(&steps, &chat)
                );
            }
            asked = waiting;
            tokio::time::sleep(STEP).await;
        }
        let last = format!("Tv{:06}", GAMES.len() - 1);
        assert!(
            watched.contains(&last),
            "the channel's last game was never watched: {}",
            context(&steps, &chat)
        );
        if tracing() {
            eprintln!(
                "{} at {:?}",
                context(&steps, &chat),
                Instant::now() - started
            );
        }
        profile.core.close().await;
    });
}

#[test]
fn random_tv_chats_show_what_lichess_has() {
    random::check(50, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
