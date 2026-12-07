//! The online-play session over local fixtures: recovery, protection, attachments and
//! cancellation; actions, chat, lobby, challenges and seeks; and that a move is sent once,
//! a dropped game stream reconnects, and a tournament join and withdrawal use the account's login.

use crate::fixtures;
use crate::support::until;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{MemoryStore, Recording, Reply, Request, capabilities_for, http_client, serve};
use futures_util::future::BoxFuture;
use kchess_contracts::Variant;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{Assistance, ChallengeColor, ChatRoom, TournamentSystem};
use kchess_core_base::host::Host;
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::challenges::{ChallengeInfo, PlayerRef, TimeControl};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource};
use kchess_core_lichess::lichess::online::{OnlineAction, OnlineOptions, OnlineSession, Resumed};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::stream::Backoff;
use serde_json::{Number, Value, json};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// One scripted answer of the token source.
#[derive(Clone)]
enum Script {
    /// The token, or none when the account has no login.
    Now(Option<String>),
    /// Waits for the gate, then answers.
    Gate(watch::Receiver<bool>, Option<String>),
    /// Waits for the gate, then the credential store fails.
    Fail(watch::Receiver<bool>, String),
}

/// Tokens per account. Each account answers with its queued scripts in order; the last one
/// repeats. An account with nothing queued answers `<account>-token`.
#[derive(Default)]
struct ScriptedTokens {
    queued: Mutex<HashMap<String, VecDeque<Script>>>,
    calls: Mutex<HashMap<String, usize>>,
}

impl ScriptedTokens {
    fn set(&self, account: &str, script: Script) {
        self.queued
            .lock()
            .unwrap()
            .insert(account.to_lowercase(), VecDeque::from([script]));
    }

    fn queue(&self, account: &str, scripts: Vec<Script>) {
        self.queued
            .lock()
            .unwrap()
            .insert(account.to_lowercase(), VecDeque::from(scripts));
    }

    fn calls_for(&self, account: &str) -> usize {
        self.calls
            .lock()
            .unwrap()
            .get(&account.to_lowercase())
            .copied()
            .unwrap_or(0)
    }
}

impl TokenSource for ScriptedTokens {
    fn token<'a>(&'a self, account: &'a str) -> BoxFuture<'a, CoreResult<Option<String>>> {
        Box::pin(async move {
            let key = account.to_lowercase();
            *self.calls.lock().unwrap().entry(key.clone()).or_default() += 1;
            let script = {
                let mut queued = self.queued.lock().unwrap();
                match queued.get_mut(&key) {
                    Some(queue) if queue.len() > 1 => queue.pop_front(),
                    Some(queue) => queue.front().cloned(),
                    None => None,
                }
            };
            match script.unwrap_or_else(|| Script::Now(Some(format!("{account}-token")))) {
                Script::Now(token) => Ok(token),
                Script::Gate(mut gate, token) => {
                    while !*gate.borrow() {
                        if gate.changed().await.is_err() {
                            break;
                        }
                    }
                    Ok(token)
                }
                Script::Fail(mut gate, message) => {
                    while !*gate.borrow() {
                        if gate.changed().await.is_err() {
                            break;
                        }
                    }
                    Err(CoreError::new(message))
                }
            }
        })
    }
}

fn policy(host: &Arc<Recording>) -> Arc<Policy> {
    Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    )
}

/// A session over the fixture at `base`, with `store`'s accounts and `tokens`.
fn session(
    base: &str,
    host: &Arc<Recording>,
    store: &Arc<MemoryStore>,
    tokens: &Arc<ScriptedTokens>,
) -> OnlineSession {
    session_with(base, host, store, tokens, Backoff::default())
}

/// `session`, with dropped streams reconnecting after `backoff`.
fn session_with(
    base: &str,
    host: &Arc<Recording>,
    store: &Arc<MemoryStore>,
    tokens: &Arc<ScriptedTokens>,
    backoff: Backoff,
) -> OnlineSession {
    let client = LichessClient::with_base(base, policy(host));
    let lichess = Arc::new(Lichess::new(
        client,
        capabilities_for(host),
        Arc::clone(store) as Arc<dyn kchess_core_lichess::lichess::accounts::LichessStore>,
        Arc::clone(tokens) as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    ));
    OnlineSession::with_backoff(lichess, backoff)
}

fn rig(accounts: &[(&str, bool)]) -> (Arc<Recording>, Arc<MemoryStore>, Arc<ScriptedTokens>) {
    (
        Arc::new(Recording::default()),
        MemoryStore::with_accounts(accounts),
        Arc::new(ScriptedTokens::default()),
    )
}

/// Every payload the host received for `event`, in order.
fn emitted(host: &Recording, event: &str) -> Vec<Value> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == event)
        .map(|(_, payload)| payload.clone())
        .collect()
}

fn states(host: &Recording) -> Vec<Value> {
    emitted(host, "online:state")
}

fn has_state(host: &Recording, phase: &str, game: &str) -> bool {
    states(host)
        .iter()
        .any(|state| state["phase"] == phase && state["gameId"] == game)
}

/// The default answer of the account and game routes: a game of Alice's, and every stream
/// refused (`401`).
fn refuse(seen: &Request) -> Reply {
    Reply::Json(
        401,
        json!({ "error": format!("refused {}", seen.path()) }).to_string(),
    )
}

fn incoming(overrides: Value) -> ChallengeInfo {
    let mut info = ChallengeInfo {
        id: "Chal1234".into(),
        account: "Alice".into(),
        direction: kchess_contracts::types::ChallengeDirection::In,
        opponent: PlayerRef {
            name: "Bob".into(),
            rating: None,
            title: None,
            provisional: None,
            online: None,
        },
        variant: "standard".into(),
        variant_name: "Standard".into(),
        rated: false,
        speed: "rapid".into(),
        time_control: TimeControl::Clock {
            limit: Number::from(600),
            increment: Number::from(0),
        },
        color: kchess_contracts::types::ChallengeColor::Random,
        rematch_of: None,
        initial_fen: None,
        playable: true,
        problem: None,
        received_at: 0,
    };
    if let Some(id) = overrides.get("id").and_then(Value::as_str) {
        info.id = id.into();
    }
    if let Some(account) = overrides.get("account").and_then(Value::as_str) {
        info.account = account.into();
    }
    if overrides.get("correspondence").is_some() {
        info.time_control = TimeControl::Correspondence {
            days: Number::from(3),
        };
    }
    info
}

fn seek_options(target: Option<&str>) -> OnlineOptions {
    OnlineOptions {
        minutes: 10,
        increment: 0,
        days: None,
        variant: None,
        fen: None,
        color: ChallengeColor::Random,
        rated: false,
        target: target.map(str::to_string),
        account: None,
        ai_level: None,
    }
}

/// The form fields of a request body, decoded.
fn form(seen: &Request) -> Vec<(String, String)> {
    reqwest::Url::parse(&format!("http://fixture.invalid/?{}", seen.body))
        .expect("form body")
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

fn field(seen: &Request, name: &str) -> Option<String> {
    form(seen)
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/* ── session ───────────────────────────────────────────────── */

#[tokio::test]
async fn keeps_assistance_blocked_after_a_failed_game_stream_and_cancellation_until_the_server_confirms_no_game()
 {
    let playing = Arc::new(Mutex::new(
        json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }),
    ));
    let shared = Arc::clone(&playing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(200, shared.lock().unwrap().to_string()),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);

    assert_eq!(
        online.resume().await.unwrap(),
        Some(Resumed {
            id: "AbCd1234".into(),
            account: "Alice".into()
        })
    );
    until("auth-required", || {
        has_state(&host, "auth-required", "AbCd1234")
    })
    .await;
    assert!(online.playing());
    online.cancel();
    assert!(
        online.playing(),
        "a cancelled session keeps the game protected"
    );

    *playing.lock().unwrap() = json!({ "nowPlaying": [] });
    assert_eq!(online.resume().await.unwrap(), None);
    assert!(!online.playing());
    online.close();
}

#[tokio::test]
async fn aborts_an_outstanding_challenge_and_sends_no_more_once_cancelled() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    online.cancel();
    // Lichess answers after the cancel: the late challenge is still cancelled, once.
    let _ = gate_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(outcome.as_ref().is_err_and(|cause| cause.aborted));
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    assert_eq!(fixture.to("/api/challenge/Bob").len(), 1);
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.cancel();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/challenge/Bob").len(), 1);
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.close();
}

/// A start dropped by its caller while Lichess creates the challenge (a window that closed, a
/// call the service cancelled) still withdraws the challenge once Lichess names it, and stops the
/// event stream it opened. Dropped at its await, it once left both running: the opponent could
/// still accept.
#[tokio::test]
async fn a_challenge_whose_start_is_dropped_is_withdrawn() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    result.abort();
    assert!(result.await.is_err_and(|joined| joined.is_cancelled()));
    let _ = gate_tx.send(true);
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.close();
}

/// Lichess names the challenge before the start that asked for it is dropped, but after the
/// creation last looked whether it was cancelled: the start never took the challenge over, and
/// it stayed open. The dropped start withdraws it.
#[tokio::test]
async fn a_challenge_named_just_before_its_start_is_dropped_is_withdrawn() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let options = seek_options(Some("Bob"));
    let mut start = Box::pin(online.start(&options));
    tokio::select! {
        _ = &mut start => panic!("answered before Lichess"),
        _ = fixture.requested("/api/challenge/Bob", 1) => {}
    }
    // Lichess answers while nothing polls the start, which is then dropped.
    let _ = gate_tx.send(true);
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(start);
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.close();
}

/// A challenge whose creation fails after the player cancelled it ends as cancelled, with nothing
/// to show.
#[tokio::test]
async fn a_challenge_that_fails_after_the_cancel_ends_as_cancelled() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(400, json!({ "error": "No" }).to_string())),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    online.cancel();
    let _ = gate_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(
        outcome.as_ref().is_err_and(|cause| cause.aborted),
        "{outcome:?}"
    );
    online.close();
}

/// What a game may be is checked before anything is asked of Lichess: a position only for a
/// casual challenge, Blitz and up for a challenge, Rapid and up for a seek, any clock by
/// correspondence. What passes is asked for as a challenge, a seek or a correspondence game.
#[tokio::test]
async fn a_game_is_checked_before_it_is_asked_for() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "Chal1234", "url": "https://lichess.org/Chal1234" }).to_string(),
        ),
        ("POST", "/api/board/seek") if field(seen, "days").is_some() => Reply::Json(
            200,
            json!({ "id": "Corr1234", "url": "https://lichess.org/Corr1234" }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    const FEN: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    let clock = |minutes: u32, target: Option<&str>| OnlineOptions {
        minutes,
        ..seek_options(target)
    };
    let by_post = |options: OnlineOptions| OnlineOptions {
        days: Some(3),
        ..options
    };
    // What was asked for (the challenge's id, a seek, a correspondence game), or the refusal.
    let cases: Vec<(OnlineOptions, Result<&str, &str>)> = vec![
        (
            OnlineOptions {
                fen: Some(String::new()),
                ..clock(10, None)
            },
            Ok("seek"),
        ),
        (
            OnlineOptions {
                fen: Some(FEN.into()),
                ..clock(10, Some("Bob"))
            },
            Ok("Chal1234"),
        ),
        (clock(1, Some("Bob")), Err("even for direct challenges")),
        (clock(3, Some("Bob")), Ok("Chal1234")),
        (by_post(clock(1, Some("Bob"))), Ok("correspondence")),
        (clock(1, None), Err("for public seeks")),
        (clock(3, None), Err("for public seeks")),
        (by_post(clock(1, None)), Ok("correspondence")),
        (clock(10, None), Ok("seek")),
    ];
    for (options, expected) in cases {
        let (host, store, tokens) = rig(&[("Alice", true)]);
        let online = session(&fixture.base, &host, &store, &tokens);
        let asked = fixture.to("/api/challenge/Bob").len() + fixture.to("/api/board/seek").len();
        let started = online.start(&options).await;
        let answer = match &started {
            Ok(result) if result.correspondence == Some(true) => Ok("correspondence"),
            Ok(result) if result.seeking == Some(true) => Ok("seek"),
            Ok(result) => Ok(result.id.as_deref().unwrap_or("")),
            Err(cause) => Err(cause.message.as_str()),
        };
        match expected {
            Ok(wanted) => assert_eq!(answer, Ok(wanted), "{options:?}"),
            Err(part) => {
                assert!(
                    answer.is_err_and(|message| message.contains(part)),
                    "{options:?}: {answer:?}"
                );
                let now =
                    fixture.to("/api/challenge/Bob").len() + fixture.to("/api/board/seek").len();
                assert_eq!(now, asked, "a refused game asks nothing: {options:?}");
            }
        }
        online.cancel();
        online.close();
    }
}

/// A refused challenge explains the Board API's limits for challenges with Lichess's reason.
#[tokio::test]
async fn a_refused_challenge_explains_the_board_api_limits() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            400,
            json!({ "error": "Bob takes no challenges" }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let options = OnlineOptions {
        minutes: 3,
        ..seek_options(Some("Bob"))
    };
    let error = online.start(&options).await.unwrap_err();
    assert!(!error.aborted);
    assert!(
        error
            .message
            .starts_with("Lichess rejected this Blitz (3+0) challenge: Bob takes no challenges."),
        "{}",
        error.message
    );
    online.close();
}

/// A correspondence game asked for leaves nothing waiting: the account's idle stream opens again
/// to hear when it is accepted.
#[tokio::test]
async fn a_correspondence_game_asked_for_reopens_the_idle_stream() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/board/seek") => Reply::Json(
            200,
            json!({ "id": "Corr1234", "url": "https://lichess.org/Corr1234" }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let options = OnlineOptions {
        days: Some(3),
        ..seek_options(None)
    };
    let started = online.start(&options).await.unwrap();
    assert_eq!(started.correspondence, Some(true));
    fixture.requested("/api/stream/event", 2).await;
    online.close();
}

/// Leaving a correspondence game on the board lets go of its protection: unlike a real-time
/// game, nothing is lost by stepping away from it, so it keeps nothing else off the board.
#[tokio::test]
async fn leaving_a_correspondence_game_lets_go_of_its_protection() {
    let game: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&game);
    let fixture = serve(move |seen| match seen.path() {
        "/api/board/game/stream/Corr1234" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .open("Alice", "Corr1234")
        .await
        .expect("the game opens");
    fixture
        .requested("/api/board/game/stream/Corr1234", 1)
        .await;
    let sender = game.lock().unwrap().clone().unwrap();
    let full = json!({
        "type": "gameFull",
        "id": "Corr1234",
        "white": {},
        "black": {},
        "speed": "correspondence",
        "state": { "type": "gameState", "moves": "", "status": "started" },
    });
    sender.send(format!("{full}\n")).unwrap();
    until("the game to reach the window", || {
        emitted(&host, "online:event")
            .iter()
            .any(|event| event["type"] == "gameFull")
    })
    .await;
    assert!(online.playing());
    // A real-time game may be looked for while it is on the board.
    let started = online
        .start(&seek_options(None))
        .await
        .expect("a seek beside a correspondence game");
    assert_eq!(started.seeking, Some(true));
    online.cancel();
    assert!(!online.playing());
    online.close();
}

/// Each cancel moves the session on: a state reported after it says so, and a stream from before
/// it is rejected as stale.
#[tokio::test]
async fn each_cancel_moves_the_session_on() {
    let fixture = serve(|_| Reply::Hang).await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    // Recovery is unverified at first, so each cancel reports the session it leaves behind.
    online.cancel();
    online.cancel();
    let sessions: Vec<Value> = states(&host)
        .iter()
        .map(|state| state["session"].clone())
        .collect();
    assert!(sessions.len() >= 2, "{sessions:?}");
    assert_ne!(sessions[sessions.len() - 1], sessions[sessions.len() - 2]);
    online.close();
}

/// A challenge Lichess answered is the session's: cancelling the session withdraws it, and
/// withdrawing another challenge leaves it the session's.
#[tokio::test]
async fn an_answered_challenge_is_withdrawn_with_the_session_but_not_with_another() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .start(&seek_options(Some("Bob")))
        .await
        .expect("the challenge is sent");
    online
        .withdraw_challenge(&incoming(json!({ "id": "Other999" })))
        .await
        .expect("another challenge is withdrawn");
    online.cancel();
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    online.close();
}

/// A new seek ends the session before it: the challenge Lichess answered is withdrawn.
#[tokio::test]
async fn a_new_seek_withdraws_the_answered_challenge_before_it() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .start(&seek_options(Some("Bob")))
        .await
        .expect("the challenge is sent");
    let seeking = online.clone();
    let seek = tokio::spawn(async move { seeking.start(&seek_options(None)).await });
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    online.close();
    let _ = seek.await;
}

/// 2026-11-15: the cancel of a challenge ended by Cancel waited on the session staying the same,
/// so a seek started before that cancel ran left the challenge open on Lichess to be accepted.
#[tokio::test]
async fn a_seek_started_right_after_cancel_still_withdraws_the_challenge() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .start(&seek_options(Some("Bob")))
        .await
        .expect("the challenge is sent");
    online.cancel();
    // The seek begins before the cancel's own task has run.
    let seeking = online.clone();
    let mut seek = Box::pin(async move { seeking.start(&seek_options(None)).await });
    let _ = futures_util::poll!(&mut seek);
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    online.close();
    drop(seek);
}

/// A real-time game on the board, or one left protected by a dropped connection, keeps any other
/// game from starting or opening until it is verified over; the protected game itself opens.
#[tokio::test]
async fn a_protected_game_keeps_other_games_out_but_opens_itself() {
    const LIMIT: Duration = Duration::from_secs(5);
    const REFUSED: &str = "Reconnect to your current game";
    let (_host, _fixture, online) = playing(|_| None).await;
    let started = tokio::time::timeout(LIMIT, online.start(&seek_options(None)))
        .await
        .expect("refused at once");
    assert!(started.is_err_and(|cause| cause.message.contains(REFUSED)));
    // The connection drops: the board is empty, the game stays protected.
    online.cancel();
    assert!(online.playing());
    let started = tokio::time::timeout(LIMIT, online.start(&seek_options(None)))
        .await
        .expect("refused at once");
    assert!(started.is_err_and(|cause| cause.message.contains(REFUSED)));
    let other = tokio::time::timeout(LIMIT, online.open("Alice", "Other123"))
        .await
        .expect("refused at once");
    assert!(other.is_err_and(|cause| cause.message.contains(REFUSED)));
    // The protected game itself is not refused: it attaches (here, to a stream that never answers).
    if let Ok(itself) =
        tokio::time::timeout(Duration::from_millis(300), online.open("Alice", "AbCd1234")).await
    {
        assert!(itself.is_ok() || itself.is_err_and(|cause| !cause.message.contains(REFUSED)));
    }
    online.close();
}

/// A refused public seek explains the Board API's matchmaking limits. It was matched by its
/// endpoint's text, so the explanation depended on how the error happened to name the request.
#[tokio::test]
async fn a_refused_public_seek_explains_the_board_api_limits() {
    let fixture = serve(|seen| match seen.path() {
        "/api/board/seek" => Reply::Json(400, json!({ "error": "Bad request" }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let started = online.start(&seek_options(None)).await.unwrap();
    assert_eq!(started.seeking, Some(true));
    crate::support::wire::assert_wire("startOnline.seeking", &started);
    until("the refusal is explained", || {
        emitted(&host, "online:error").iter().any(|message| {
            message
                .as_str()
                .is_some_and(|text| text.starts_with("Lichess rejected this public seek."))
        })
    })
    .await;
    online.close();
}

/// A seek that fails for another reason than a refusal shows that reason, not the matchmaking
/// limits.
#[tokio::test]
async fn a_seek_that_fails_otherwise_shows_its_own_reason() {
    let fixture = serve(|seen| match seen.path() {
        "/api/board/seek" => Reply::Json(404, json!({ "error": "No seeks today" }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.start(&seek_options(None)).await.unwrap();
    until("the failure is shown", || {
        !emitted(&host, "online:error").is_empty()
    })
    .await;
    assert_eq!(
        emitted(&host, "online:error"),
        [json!("No seeks today.")],
        "shown once, as Lichess said it"
    );
    online.close();
}

/// A game stream that keeps failing gives up after its reconnects: the game's page offers to
/// reconnect, and the player is told the connection is lost.
#[tokio::test]
async fn a_game_stream_that_keeps_failing_is_reported_lost() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        "/api/board/game/stream/AbCd1234" => {
            Reply::Json(500, json!({ "error": "Down" }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let backoff = Backoff {
        first: Duration::from_millis(1),
        most: Duration::from_millis(1),
    };
    let online = session_with(&fixture.base, &host, &store, &tokens, backoff);
    online.resume().await.unwrap();
    until("the connection is reported lost", || {
        !emitted(&host, "online:error").is_empty()
    })
    .await;
    assert_eq!(
        emitted(&host, "online:error"),
        [json!(
            "Lost connection to Lichess. Check your network and reopen the game."
        )]
    );
    assert!(states(&host).iter().any(|state| {
        state["phase"] == "disconnected"
            && state["gameId"] == "AbCd1234"
            && state["message"] == "Lost connection to Lichess. Reconnect to recover the game."
    }));
    online.close();
}

/// Lichess keeps one board stream per player and game: a game open in KChess on two devices had
/// each close the other's stream as it reconnected, so both showed "Connection interrupted"
/// about once a second and the game could not be played. A stream that Lichess closes just after
/// it opened, twice, with the game still on, is now left to the other device.
#[tokio::test]
async fn a_game_stream_another_device_keeps_taking_is_left_to_it() {
    let opened = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opened);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "blitz" }] }).to_string(),
        ),
        "/api/board/game/stream/AbCd1234" => {
            counted.fetch_add(1, Ordering::SeqCst);
            let full = json!({
                "type": "gameFull",
                "id": "AbCd1234",
                "white": {},
                "black": {},
                "speed": "blitz",
                "state": { "type": "gameState", "moves": "e2e4", "status": "started" },
            });
            // The game's opening record, then the stream closed: another device opened it.
            Reply::Text(200, "application/x-ndjson", format!("{full}\n"))
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let backoff = Backoff {
        first: Duration::from_millis(1),
        most: Duration::from_millis(1),
    };
    let online = session_with(&fixture.base, &host, &store, &tokens, backoff);
    online.resume().await.unwrap();
    until("the game is left to the other device", || {
        states(&host)
            .iter()
            .any(|state| state["kind"] == "elsewhere")
    })
    .await;
    let last = states(&host).last().unwrap().clone();
    assert_eq!(last["phase"], "disconnected");
    assert_eq!(last["gameId"], "AbCd1234");
    assert_eq!(
        last["message"],
        "This game is open on another device. Reconnect to play it here."
    );
    // Once taken back after the first close, then left: no stream keeps opening.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(opened.load(Ordering::SeqCst), 2);
    assert!(emitted(&host, "online:error").is_empty());
    online.close();
}

/// Every 403 asked to reconnect, though one that is not about the login (Lichess refusing the
/// request itself) is not mended by reconnecting.
#[tokio::test]
async fn a_403_that_is_not_about_the_login_does_not_ask_to_reconnect() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(403, json!({ "error": "Forbidden" }).to_string()),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert!(online.resume().await.is_err());
    assert_eq!(states(&host).last().unwrap()["phase"], "disconnected");
    online.close();

    // A refused login still does.
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(401, json!({ "error": "No such token" }).to_string()),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert!(online.resume().await.is_err());
    assert_eq!(states(&host).last().unwrap()["phase"], "auth-required");
    online.close();
}

#[tokio::test]
async fn a_refused_start_leaves_the_pending_challenge_running() {
    // Validation ran after the running challenge was cancelled, so a bad request ended it.
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (_host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &_host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    let mut bullet = seek_options(Some("Carol"));
    bullet.minutes = 1;
    let refused = online.start(&bullet).await;
    assert!(refused.is_err_and(|cause| !cause.aborted));
    let _ = gate_tx.send(true);
    assert!(
        result.await.unwrap().is_ok(),
        "the first challenge was not aborted"
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(fixture.to("/api/challenge/AbCd1234/cancel").is_empty());
    online.close();
}

#[tokio::test]
async fn prevents_streams_and_challenges_when_cancelled_before_credentials_arrive() {
    let fixture = serve(|_| Reply::Json(200, json!({ "ok": true }).to_string())).await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let (login_tx, login) = watch::channel(false);
    tokens.set("Alice", Script::Gate(login, Some("Alice-token".into())));
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
    online.cancel();
    let _ = login_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(outcome.is_err_and(|cause| cause.aborted));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        fixture.requests().is_empty(),
        "nothing was opened or posted"
    );
    online.close();
}

#[tokio::test]
async fn retains_live_game_protection_when_the_owning_credentials_or_account_disappear() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.resume().await.unwrap();
    until("auth-required", || {
        has_state(&host, "auth-required", "AbCd1234")
    })
    .await;
    online.cancel();
    tokens.set("Alice", Script::Now(None));
    store.accounts.lock().unwrap().clear();
    let before = fixture.requests().len();
    let error = online.resume().await.unwrap_err();
    assert!(error.message.contains("login is unavailable"));
    assert_eq!(fixture.requests().len(), before, "no request was made");
    assert!(online.playing());
    let last = states(&host).pop().unwrap();
    assert_eq!(
        (
            last["phase"].as_str(),
            last["gameId"].as_str(),
            last["account"].as_str()
        ),
        (Some("auth-required"), Some("AbCd1234"), Some("Alice"))
    );
    online.close();
}

#[tokio::test]
async fn ignores_a_cancelled_resume_before_missing_credentials_arrive() {
    let fixture = serve(|_| Reply::Json(200, json!({ "nowPlaying": [] }).to_string())).await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let (token_tx, token) = watch::channel(false);
    tokens.set("Alice", Script::Gate(token, None));
    let online = session(&fixture.base, &host, &store, &tokens);
    let resuming = online.clone();
    let pending = tokio::spawn(async move { resuming.resume().await });
    until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
    online.cancel();
    let count = states(&host).len();
    let _ = token_tx.send(true);
    let outcome = pending.await.unwrap();
    assert!(outcome.is_err_and(|cause| cause.aborted));
    assert_eq!(states(&host).len(), count);
    assert!(fixture.to("/api/account/playing").is_empty());
    online.close();
}

#[tokio::test]
async fn blocks_startup_assistance_through_pending_and_failed_verification_then_clears_after_an_authoritative_retry()
 {
    let (release, gate) = watch::channel(false);
    let answers = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&answers);
    let fixture = serve(move |seen| {
        if seen.path() != "/api/account/playing" {
            return refuse(seen);
        }
        if counter.fetch_add(1, Ordering::SeqCst) == 0 {
            Reply::Gated(
                gate.clone(),
                Box::new(Reply::Json(503, json!({ "error": "down" }).to_string())),
            )
        } else {
            Reply::Json(200, json!({ "nowPlaying": [] }).to_string())
        }
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert!(online.assistance_blocked());
    assert!(!online.playing());
    let resuming = online.clone();
    let pending = tokio::spawn(async move { resuming.resume().await });
    until("checking", || has_state(&host, "checking", "")).await;
    assert!(online.assistance_blocked());
    let _ = release.send(true);
    assert!(pending.await.unwrap().is_err());
    assert!(online.assistance_blocked());
    assert_eq!(states(&host).last().unwrap()["phase"], "disconnected");
    assert_eq!(online.resume().await.unwrap(), None);
    assert!(!online.assistance_blocked());
    online.close();
}

/// The check for a game in progress finds a bullet game the Board API cannot play: nothing opens,
/// but assistance stays locked, and a later check that finds it over lends it again. It once
/// skipped such games and unlocked assistance in the middle of one.
#[tokio::test]
async fn a_check_that_finds_a_live_game_played_elsewhere_keeps_assistance_locked() {
    use kchess_contracts::types::Assistance;
    let checks = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&checks);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => {
            let now_playing = if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                json!([{ "gameId": "Else1234", "fullId": "Else1234abcd", "speed": "bullet",
                    "compat": { "board": false } }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": now_playing }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let (_host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &_host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::LiveGame);
    assert!(!online.playing(), "it does not open here");
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.close();
}

/// 2026-11-10, Windows CI: the check for a game in progress failed, and a seek started after it
/// reported "disconnected" over the seek: the page never showed it, while it was open on Lichess.
/// The seek is reported as nothing to reconnect to; assistance stays blocked until a check
/// answers.
#[tokio::test]
async fn a_seek_after_a_failed_check_is_not_reported_as_a_game_to_reconnect_to() {
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/account/playing") => Reply::Json(503, json!({ "error": "down" }).to_string()),
        ("POST", "/api/board/seek") => Reply::Hang,
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert!(online.resume().await.is_err());
    assert_eq!(states(&host).last().unwrap()["phase"], "disconnected");
    let reported = states(&host).len();
    let seeking = online.clone();
    let seek = tokio::spawn(async move { seeking.start(&seek_options(None)).await });
    fixture.requested("/api/board/seek", 1).await;
    assert!(
        states(&host)[reported..]
            .iter()
            .all(|state| state["phase"] != "disconnected"),
        "{:?}",
        &states(&host)[reported..]
    );
    assert!(online.assistance_blocked());
    online.close();
    let _ = seek.await;
}

#[tokio::test]
async fn clears_startup_protection_immediately_with_no_connected_accounts() {
    let fixture = serve(|_| Reply::Json(200, json!({ "nowPlaying": [] }).to_string())).await;
    let (host, store, tokens) = rig(&[]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap(), None);
    assert!(!online.assistance_blocked());
    assert!(fixture.requests().is_empty());
    online.close();
}

#[tokio::test]
async fn keeps_startup_protection_when_any_account_is_unverified_or_the_response_is_malformed() {
    let phase = Arc::new(AtomicUsize::new(0));
    let switch = Arc::clone(&phase);
    let fixture = serve(move |seen| {
        if seen.path() != "/api/account/playing" {
            return refuse(seen);
        }
        let stage = switch.load(Ordering::SeqCst);
        match (stage, seen.header("Authorization")) {
            (0, Some("Bearer Bob-token")) => {
                Reply::Json(503, json!({ "error": "offline" }).to_string())
            }
            (0, _) => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
            _ => Reply::Json(200, json!({}).to_string()),
        }
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert!(online.resume().await.is_err());
    assert!(online.assistance_blocked());
    phase.store(1, Ordering::SeqCst);
    let error = online.resume().await.unwrap_err();
    assert!(error.message.contains("invalid ongoing-game response"));
    assert!(online.assistance_blocked());
    online.close();
}

#[tokio::test]
async fn forgets_account_and_game_recovery_on_explicit_logout_and_rejects_a_late_stream() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }).to_string(),
        ),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.resume().await.unwrap();
    until("auth-required", || {
        has_state(&host, "auth-required", "AbCd1234")
    })
    .await;
    online.logout(None);
    assert!(!online.playing());
    assert!(!online.assistance_blocked());
    let last = states(&host).pop().unwrap();
    assert_eq!(
        (
            last["account"].as_str(),
            last["gameId"].as_str(),
            last["phase"].as_str()
        ),
        (Some(""), Some(""), Some("idle"))
    );
    store.accounts.lock().unwrap().clear();
    assert_eq!(online.resume().await.unwrap(), None);
    assert!(!online.assistance_blocked());
    online.close();
}

#[tokio::test]
async fn preserves_another_accounts_playing_session_when_logging_out_an_unrelated_account() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }).to_string(),
        ),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.resume().await.unwrap();
    until("auth-required", || {
        has_state(&host, "auth-required", "AbCd1234")
    })
    .await;
    let count = states(&host).len();
    online.logout(Some(&["Bob".to_string()]));
    assert!(online.playing());
    assert!(online.assistance_blocked());
    assert_eq!(states(&host).len(), count);
    online.logout(Some(&["Alice".to_string()]));
    assert!(!online.playing());
    let last = states(&host).pop().unwrap();
    assert_eq!(last["phase"], "idle");
    online.close();
}

/// A small deterministic generator (the seeded runs of the property test).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % bound
    }
}

#[tokio::test]
async fn retains_protection_through_generated_credential_and_network_failures_until_authoritative_recovery()
 {
    let mut generator = Lcg(7);
    for _run in 0..25 {
        let length = 1 + generator.next(10) as usize;
        let actions: Vec<&str> = (0..length)
            .map(|_| ["cancel", "credentials", "network"][generator.next(3) as usize])
            .collect();
        let network_down = Arc::new(AtomicBool::new(false));
        let down = Arc::clone(&network_down);
        let fixture = serve(move |seen| match seen.path() {
            "/api/account/playing" if down.load(Ordering::SeqCst) => {
                Reply::Json(503, json!({ "error": "offline" }).to_string())
            }
            "/api/account/playing" => Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }).to_string(),
            ),
            _ => refuse(seen),
        })
        .await;
        let (host, store, tokens) = rig(&[("Alice", true)]);
        let online = session(&fixture.base, &host, &store, &tokens);
        online.resume().await.unwrap();
        for action in &actions {
            online.cancel();
            if *action != "cancel" {
                if *action == "credentials" {
                    tokens.set("Alice", Script::Now(None));
                } else {
                    tokens.set("Alice", Script::Now(Some("Alice-token".into())));
                    network_down.store(true, Ordering::SeqCst);
                }
                assert!(online.resume().await.is_err());
            }
            assert!(online.playing(), "protected after {actions:?}");
            assert!(online.assistance_blocked(), "blocked after {actions:?}");
        }
        tokens.set("Alice", Script::Now(Some("Alice-token".into())));
        network_down.store(false, Ordering::SeqCst);
        // Authoritative recovery: the server now reports no game.
        let empty = serve(|_| Reply::Json(200, json!({ "nowPlaying": [] }).to_string())).await;
        let online = session(&empty.base, &host, &store, &tokens);
        assert_eq!(online.resume().await.unwrap(), None);
        assert!(!online.playing());
        assert!(!online.assistance_blocked());
        online.close();
        drop(online);
    }
}

#[tokio::test]
async fn rejects_an_attachment_whose_credentials_arrive_after_cancel_close_or_logout() {
    for action in ["cancel", "close", "logout"] {
        let fixture = serve(|_| Reply::Hang).await;
        let (host, store, tokens) = rig(&[("Alice", true)]);
        let (token_tx, token) = watch::channel(false);
        tokens.set("Alice", Script::Gate(token, Some("Alice-token".into())));
        let online = session(&fixture.base, &host, &store, &tokens);
        let attaching = online.clone();
        let pending = tokio::spawn(async move { attaching.attach("Alice", "AbCd1234").await });
        until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
        match action {
            "cancel" => online.cancel(),
            "close" => online.close(),
            _ => online.logout(Some(&["Alice".to_string()])),
        }
        let _ = token_tx.send(true);
        let outcome = pending.await.unwrap();
        assert!(outcome.is_err_and(|cause| cause.aborted), "{action}");
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(
            fixture.to("/api/board/game/stream/AbCd1234").is_empty(),
            "{action}"
        );
        assert!(!online.playing(), "{action}");
        online.close();
    }
}

#[tokio::test]
async fn keeps_the_newer_attachment_when_an_older_account_login_arrives_late() {
    let fixture = serve(|_| Reply::Hang).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let (alice_tx, alice) = watch::channel(false);
    tokens.set("Alice", Script::Gate(alice, Some("Alice-token".into())));
    let online = session(&fixture.base, &host, &store, &tokens);
    let older = online.clone();
    let pending = tokio::spawn(async move { older.attach("Alice", "AbCd1234").await });
    until("alice requested", || tokens.calls_for("Alice") >= 1).await;
    online.attach("Bob", "Other123").await.unwrap();
    fixture
        .requested("/api/board/game/stream/Other123", 1)
        .await;
    let games = fixture.to("/api/board/game/stream/Other123");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].header("Authorization"), Some("Bearer Bob-token"));
    let _ = alice_tx.send(true);
    assert!(pending.await.unwrap().is_err_and(|cause| cause.aborted));
    assert_eq!(
        fixture.to("/api/board/game/stream/AbCd1234").len(),
        0,
        "the superseded attachment opened nothing"
    );
    assert!(online.playing());
    online.close();
}

#[tokio::test]
async fn supersedes_a_pending_attachment_with_authoritative_recovery() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let (token_tx, token) = watch::channel(false);
    tokens.queue(
        "Alice",
        vec![
            Script::Gate(token, Some("Alice-token".into())),
            Script::Now(Some("Alice-token".into())),
        ],
    );
    let online = session(&fixture.base, &host, &store, &tokens);
    let attaching = online.clone();
    let pending = tokio::spawn(async move { attaching.attach("Alice", "AbCd1234").await });
    until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
    assert_eq!(online.resume().await.unwrap(), None);
    let _ = token_tx.send(true);
    assert!(pending.await.unwrap().is_err_and(|cause| cause.aborted));
    assert_eq!(fixture.to("/api/account/playing").len(), 1);
    assert!(!online.playing());
    online.close();
}

#[tokio::test]
async fn treats_a_late_credential_failure_for_a_cancelled_attachment_as_cancellation() {
    let fixture = serve(|_| Reply::Hang).await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let (token_tx, token) = watch::channel(false);
    // The store fails only after the cancellation: it is not an error to report.
    tokens.set("Alice", Script::Fail(token, "Old login failure".into()));
    let online = session(&fixture.base, &host, &store, &tokens);
    let attaching = online.clone();
    let pending = tokio::spawn(async move { attaching.attach("Alice", "AbCd1234").await });
    until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
    online.cancel();
    let _ = token_tx.send(true);
    assert!(pending.await.unwrap().is_err_and(|cause| cause.aborted));
    assert!(fixture.to("/api/board/game/stream/AbCd1234").is_empty());
    online.close();
}

/* ── actions ───────────────────────────────────────────────── */

/// A session attached to game AbCd1234 of Alice (a correspondence game of the same account is
/// listed first and must not be picked).
async fn playing(
    extra: impl Fn(&Request) -> Option<Reply> + Send + 'static,
) -> (Arc<Recording>, fixtures::Fixture, OnlineSession) {
    // The event stream answers at once and stays open with nothing to say, as Lichess's does. One
    // that never answered held the game stream, and every request after it, for the stream's
    // header deadline: each test of a live game took 5 s.
    let mut open = Vec::new();
    let fixture = serve(move |seen| {
        if let Some(reply) = extra(seen) {
            return reply;
        }
        match seen.path() {
            "/api/stream/event" => {
                let (events, stream) = tokio::sync::mpsc::unbounded_channel();
                open.push(events);
                Reply::Stream(stream)
            }
            "/api/account/playing" => Reply::Json(
                200,
                json!({
                    "nowPlaying": [
                        { "gameId": "Corr1234", "speed": "correspondence" },
                        { "gameId": "AbCd1234", "speed": "rapid" }
                    ]
                })
                .to_string(),
            ),
            _ => Reply::Hang,
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let tokens = Arc::new(ScriptedTokens::default());
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    crate::support::wire::assert_wire("resumeOnline.live", &resumed);
    assert_eq!(
        resumed,
        Some(Resumed {
            id: "AbCd1234".into(),
            account: "Alice".into()
        })
    );
    assert!(online.playing());
    (host, fixture, online)
}

/// One account's failed check does not end recovery: the next account's live game is found.
#[tokio::test]
async fn recovery_goes_on_past_an_account_whose_check_failed() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            Reply::Json(404, json!({ "error": "Gone" }).to_string())
        }
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    assert_eq!(
        resumed,
        Some(Resumed {
            id: "AbCd1234".into(),
            account: "Bob".into()
        })
    );
    assert_eq!(fixture.to("/api/account/playing").len(), 2);
    assert!(host.logged().contains("Game recovery check failed: Alice"));
    online.cancel();
    online.close();
}

/// Two accounts each in a game: recovery puts the first's on the board without checking the
/// second, so when the board's game ends help stays locked until every account is checked; it
/// was lent at once, during the second account's game.
#[tokio::test]
async fn recovery_that_stops_at_a_game_keeps_help_locked_for_the_unchecked_accounts() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let bob_playing = Arc::new(AtomicBool::new(true));
    let bob = Arc::clone(&bob_playing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Alice123", "speed": "rapid" }] }).to_string(),
            )
        }
        "/api/account/playing" => {
            let games = if bob.load(Ordering::SeqCst) {
                json!([{ "gameId": "Bob12345", "speed": "rapid" }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": games }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    assert_eq!(resumed.map(|found| found.id), Some("Alice123".to_string()));
    assert_eq!(
        fixture.to("/api/account/playing").len(),
        1,
        "Bob is unchecked"
    );
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let finish = json!({ "type": "gameFinish", "game": { "gameId": "Alice123" } });
    sender.send(format!("{finish}\n")).unwrap();
    until("the board's game ends", || !online.playing()).await;
    assert_ne!(online.assistance(), Assistance::Allowed);
    online.ongoing().await.expect("every account");
    assert_eq!(online.assistance(), Assistance::LiveGame, "Bob's game");
    bob_playing.store(false, Ordering::SeqCst);
    online.ongoing().await.expect("every account");
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.close();
}

/// A recovery that finds a game keeps help locked throughout: it was verified before the old
/// session ended, which lent help until the game reached the board.
#[tokio::test]
async fn a_recovery_that_finds_a_game_never_lends_help() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    assert_eq!(resumed.map(|found| found.id), Some("AbCd1234".to_string()));
    let reported: Vec<Value> = host
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:assistance")
        .map(|(_, payload)| payload.clone())
        .collect();
    assert!(!reported.contains(&json!("allowed")), "{reported:?}");
    online.cancel();
    online.close();
}

/// A recovery that finds only a game the Board API cannot play keeps help locked
/// throughout: the session ended, and reported help as lent, before that game was kept.
#[tokio::test]
async fn a_recovery_that_finds_a_game_played_elsewhere_never_lends_help() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "Bull1234", "speed": "bullet", "compat": { "board": false } }] })
                .to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    let reported: Vec<Value> = host
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:assistance")
        .map(|(_, payload)| payload.clone())
        .collect();
    assert!(!reported.contains(&json!("allowed")), "{reported:?}");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.cancel();
    online.close();
}

/// 2026-11-20: a failed check for a game in progress left help locked while every frontend took
/// it as lent. Each change of the lock is now reported, once, so they follow it: locked while
/// the check runs, still locked when it fails, lent once a check finds no game.
#[tokio::test]
async fn each_change_of_the_assistance_lock_is_reported_once() {
    let failing = Arc::new(AtomicBool::new(true));
    let fails = Arc::clone(&failing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" if fails.load(Ordering::SeqCst) => {
            Reply::Json(503, json!({ "error": "Unavailable" }).to_string())
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let reported = || -> Vec<Value> {
        host.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == "online:assistance")
            .map(|(_, payload)| payload.clone())
            .collect()
    };
    assert!(online.resume().await.is_err());
    assert_eq!(online.assistance(), Assistance::Unverified);
    assert!(online.resume().await.is_err());
    assert_eq!(
        reported(),
        [json!("unverified")],
        "a failure again changes nothing"
    );
    failing.store(false, Ordering::SeqCst);
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::Allowed);
    assert_eq!(reported(), [json!("unverified"), json!("allowed")]);
    online.close();
}

/// A recovery after the connection dropped from Alice's live game: the first finds it, a cancel
/// leaves it protected, and the second checks Alice first, each account answering `second`.
async fn recovering_from_a_protected_game(
    accounts: &[(&str, bool)],
    second: fn(&str) -> Reply,
) -> (
    Arc<Recording>,
    fixtures::Fixture,
    OnlineSession,
    CoreResult<Option<Resumed>>,
) {
    let again = Arc::new(AtomicBool::new(false));
    let answering = Arc::clone(&again);
    let fixture = serve(move |seen| {
        let account = seen
            .header("Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|token| token.strip_suffix("-token"))
            .unwrap_or_default()
            .to_string();
        match seen.path() {
            "/api/account/playing" if answering.load(Ordering::SeqCst) => second(&account),
            "/api/account/playing" if account == "Alice" => Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
            ),
            "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
            _ => Reply::Hang,
        }
    })
    .await;
    let (host, store, tokens) = rig(accounts);
    let online = session(&fixture.base, &host, &store, &tokens);
    let first = online.resume().await.unwrap();
    assert_eq!(first.map(|found| found.account), Some("Alice".to_string()));
    online.cancel();
    assert!(online.playing(), "the left game stays protected");
    again.store(true, Ordering::SeqCst);
    let second = online.resume().await;
    (host, fixture, online, second)
}

/// The protected game's account failing its check ends the recovery: another account's game is
/// not opened over it.
#[tokio::test]
async fn the_protected_accounts_failed_check_ends_the_recovery() {
    let (host, fixture, online, second) = recovering_from_a_protected_game(
        &[("Alice", true), ("Bob", true)],
        |account| match account {
            "Alice" => Reply::Json(404, json!({ "error": "Gone" }).to_string()),
            _ => Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Bob12345", "speed": "rapid" }] }).to_string(),
            ),
        },
    )
    .await;
    assert!(second.is_err(), "{second:?}");
    let bob = fixture
        .to("/api/account/playing")
        .into_iter()
        .filter(|seen| seen.header("Authorization") == Some("Bearer Bob-token"))
        .count();
    assert_eq!(
        bob, 0,
        "the first recovery found Alice's game, and the second stops at her"
    );
    assert!(!host.logged().contains("Game recovery check failed: Alice"));
    online.close();
}

/// Another account failing its check while a game is protected does not end the recovery.
#[tokio::test]
async fn another_accounts_failed_check_does_not_end_a_protected_recovery() {
    let (host, _fixture, online, second) = recovering_from_a_protected_game(
        &[("Alice", true), ("Bob", true), ("Carol", true)],
        |account| match account {
            "Bob" => Reply::Json(404, json!({ "error": "Gone" }).to_string()),
            "Carol" => Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Carol123", "speed": "rapid" }] }).to_string(),
            ),
            _ => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        },
    )
    .await;
    assert_eq!(
        second.unwrap(),
        Some(Resumed {
            id: "Carol123".into(),
            account: "Carol".into()
        })
    );
    assert!(host.logged().contains("Game recovery check failed: Bob"));
    online.close();
}

/// An account's check that fails after the recovery was cancelled ends it there: no other
/// account is checked, and no failure is logged for a check nobody waits for.
#[tokio::test]
async fn a_check_that_fails_after_the_cancel_ends_the_recovery() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            Reply::Gated(
                gate.clone(),
                Box::new(Reply::Json(404, json!({ "error": "Gone" }).to_string())),
            )
        }
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resuming = online.clone();
    let result = tokio::spawn(async move { resuming.resume().await });
    fixture.requested("/api/account/playing", 1).await;
    online.cancel();
    let _ = gate_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(outcome.is_err(), "{outcome:?}");
    assert_eq!(fixture.to("/api/account/playing").len(), 1);
    assert!(!host.logged().contains("Game recovery check failed"));
    online.close();
}

#[tokio::test]
async fn reattaches_to_the_live_game_not_a_correspondence_one() {
    let (_host, fixture, online) = playing(|_| None).await;
    assert!(online.playing());
    fixture
        .requested("/api/board/game/stream/AbCd1234", 1)
        .await;
    assert!(fixture.to("/api/board/game/stream/Corr1234").is_empty());
    online.cancel();
    online.close();
}

#[tokio::test]
async fn game_actions_call_their_lichess_endpoints() {
    let cases: [(OnlineAction, &str, Option<&str>); 7] = [
        (
            OnlineAction::OfferDraw,
            "/api/board/game/AbCd1234/draw/yes",
            None,
        ),
        (
            OnlineAction::AcceptDraw,
            "/api/board/game/AbCd1234/draw/yes",
            None,
        ),
        (
            OnlineAction::DeclineDraw,
            "/api/board/game/AbCd1234/draw/false",
            None,
        ),
        (
            OnlineAction::ClaimVictory,
            "/api/board/game/AbCd1234/claim-victory",
            None,
        ),
        (
            OnlineAction::ClaimDraw,
            "/api/board/game/AbCd1234/claim-draw",
            None,
        ),
        (
            OnlineAction::Berserk,
            "/api/board/game/AbCd1234/berserk",
            None,
        ),
        // Time for the opponent is a round's, not the Board API's.
        (
            OnlineAction::AddTime,
            "/api/round/AbCd1234/add-time/15",
            None,
        ),
    ];
    for (action, path, _) in cases {
        let (_host, fixture, online) = playing(move |seen| {
            (seen.method == "POST").then(|| Reply::Json(200, json!({ "ok": true }).to_string()))
        })
        .await;
        online.action("AbCd1234", action).await.unwrap();
        let posts = fixture.to(path);
        assert_eq!(posts.len(), 1, "{action:?} calls {path}");
        assert_eq!(posts[0].header("Authorization"), Some("Bearer Alice-token"));
        online.cancel();
        online.close();
    }
}

#[tokio::test]
async fn refuses_actions_and_chat_for_a_game_not_on_the_board() {
    let (_host, _fixture, online) = playing(|seen| {
        (seen.method == "POST").then(|| Reply::Json(200, json!({ "ok": true }).to_string()))
    })
    .await;
    let action = online.action("Other123", OnlineAction::OfferDraw).await;
    assert!(action.unwrap_err().message.contains("Reconnect"));
    let chat = online.send_chat("Other123", "player", "hi").await;
    assert!(chat.unwrap_err().message.contains("Reconnect"));
    online.cancel();
    online.close();
}

#[tokio::test]
async fn sends_and_reads_the_player_chat_of_the_live_game() {
    let (_host, fixture, online) = playing(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/board/game/AbCd1234/chat") => {
            Some(Reply::Json(200, json!({ "ok": true }).to_string()))
        }
        ("GET", "/api/board/game/AbCd1234/chat") => Some(Reply::Json(
            200,
            json!([{ "user": "Bob", "text": "You too" }, { "bogus": 1 }]).to_string(),
        )),
        ("GET", "/api/game/AbCd1234/chat") => {
            Some(Reply::Json(200, json!({ "lines": [] }).to_string()))
        }
        _ => None,
    })
    .await;
    online
        .send_chat("AbCd1234", "player", "Good luck")
        .await
        .unwrap();
    let sent = fixture.to("/api/board/game/AbCd1234/chat");
    let post = sent.iter().find(|seen| seen.method == "POST").unwrap();
    assert_eq!(field(post, "room").as_deref(), Some("player"));
    assert_eq!(field(post, "text").as_deref(), Some("Good luck"));
    let lines = online.chat("AbCd1234").await.unwrap();
    crate::support::wire::assert_wire("onlineChat.lines", &lines);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].user, "Bob");
    assert_eq!(lines[0].text, "You too");
    assert_eq!(lines[0].room, ChatRoom::Player);
    online.cancel();
    online.close();
}

/// A chat line Lichess said though its answer failed was reported as not sent, and the player
/// who sent it again said it twice: the chat is read to tell. One Lichess did not say still fails
/// with its cause, so it may be sent again.
#[tokio::test]
async fn a_chat_line_whose_answer_failed_is_read_back() {
    for said in [true, false] {
        let posted = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen_post = Arc::clone(&posted);
        let (_host, _fixture, online) =
            playing(move |seen| match (seen.method.as_str(), seen.path()) {
                ("POST", "/api/board/game/AbCd1234/chat") => {
                    seen_post.store(said, std::sync::atomic::Ordering::SeqCst);
                    Some(Reply::Json(
                        503,
                        json!({ "error": "unavailable" }).to_string(),
                    ))
                }
                ("GET", "/api/board/game/AbCd1234/chat") => {
                    let mut lines = vec![json!({ "user": "Alice", "text": "Good luck" })];
                    if seen_post.load(std::sync::atomic::Ordering::SeqCst) {
                        lines.push(json!({ "user": "Alice", "text": "Good luck" }));
                    }
                    Some(Reply::Json(200, json!(lines).to_string()))
                }
                _ => None,
            })
            .await;
        let sent = online.send_chat("AbCd1234", "player", "Good luck").await;
        if said {
            sent.unwrap();
        } else {
            assert_eq!(
                sent.unwrap_err().kind,
                Some(kchess_contracts::ErrorKind::Unavailable)
            );
        }
        drop(posted);
        online.cancel();
        online.close();
    }
}

/// The chat of a game being played is the players' room alone: Lichess shows a player the
/// spectators' room only once the game is over, as they could tell the player what to play. It was
/// read, and shown.
#[tokio::test]
async fn a_game_being_played_reads_no_spectators_chat() {
    let (_host, fixture, online) = playing(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/board/game/AbCd1234/chat") => Some(Reply::Json(
            200,
            json!([{ "user": "Bob", "text": "Good luck" }]).to_string(),
        )),
        ("GET", "/api/game/AbCd1234/chat") => Some(Reply::Json(
            200,
            json!({ "lines": [{ "user": "Carol", "text": "Play e4" }] }).to_string(),
        )),
        _ => None,
    })
    .await;
    let lines: Vec<(String, String, &str)> = online
        .chat("AbCd1234")
        .await
        .unwrap()
        .into_iter()
        .map(|line| (line.user, line.text, line.room.as_str()))
        .collect();
    assert_eq!(lines, [("Bob".into(), "Good luck".into(), "player")]);
    assert!(fixture.to("/api/game/AbCd1234/chat").is_empty());
    online.cancel();
    online.close();
}

/// A game's chat stays open once the game is over, as on Lichess: a "Good game" sent then was
/// refused ("Reconnect to this game before chatting"), and so was the read of the chat when the
/// game's stream came back to show it over. Only that game's. Its spectators' room opens too.
#[tokio::test]
async fn the_chat_of_the_game_that_just_ended_stays_open() {
    type Slot = Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>>;
    let (events, game): (Slot, Slot) = (Arc::default(), Arc::default());
    let (events_slot, game_slot) = (Arc::clone(&events), Arc::clone(&game));
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *events_slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        (_, "/api/board/game/stream/Live1234") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *game_slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        ("POST", "/api/board/game/Live1234/chat") => {
            Reply::Json(200, json!({ "ok": true }).to_string())
        }
        ("GET", "/api/board/game/Live1234/chat") => Reply::Json(
            200,
            json!([{ "user": "Bob", "text": "Good game" }]).to_string(),
        ),
        ("GET", "/api/game/Live1234/chat") => Reply::Json(
            200,
            json!({ "lines": [{ "user": "Carol", "text": "Well played" }] }).to_string(),
        ),
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let start = json!({ "type": "gameStart", "game": { "gameId": "Live1234", "speed": "rapid" } });
    let sender = events.lock().unwrap().clone().unwrap();
    sender.send(format!("{start}\n")).unwrap();
    fixture
        .requested("/api/board/game/stream/Live1234", 1)
        .await;
    let over =
        json!({ "type": "gameState", "moves": "e2e4", "status": "resign", "winner": "black" });
    let board = game.lock().unwrap().clone().unwrap();
    board.send(format!("{over}\n")).unwrap();
    until("the game leaves the board", || !online.playing()).await;
    online
        .send_chat("Live1234", "player", "Good game")
        .await
        .unwrap();
    let post = fixture.to("/api/board/game/Live1234/chat");
    assert_eq!(post[0].header("Authorization"), Some("Bearer Alice-token"));
    let lines: Vec<(String, &str)> = online
        .chat("Live1234")
        .await
        .unwrap()
        .into_iter()
        .map(|line| (line.text, line.room.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            ("Good game".into(), "player"),
            ("Well played".into(), "spectator")
        ]
    );
    let other = online.send_chat("Other123", "player", "hi").await;
    assert!(other.unwrap_err().message.contains("Reconnect"));
    online.cancel();
    online.close();
}

#[tokio::test]
async fn keeps_the_idle_event_stream_open_for_challenges_and_closes_it_on_request() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let call = fixture.to("/api/stream/event").remove(0);
    assert_eq!(call.header("Authorization"), Some("Bearer Alice-token"));
    let sender = streams.lock().unwrap().clone().unwrap();
    online.stay_connected("");
    // Writes to the stream find it gone once the client has closed its end.
    until("the client to close the stream", || {
        let _ = sender.send("\n".into());
        sender.is_closed()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/stream/event").len(), 1, "no reconnect");
    online.close();
}

#[tokio::test]
async fn reopens_the_idle_event_stream_after_it_ended_on_its_own() {
    // An ended stream stayed registered as running, so challenges stopped for the session.
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    tokens.queue(
        "Alice",
        vec![Script::Now(None), Script::Now(Some("Alice-token".into()))],
    );
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    until("auth-required", || {
        emitted(&host, "online:lobby")
            .iter()
            .any(|state| state["phase"] == "auth-required")
    })
    .await;
    // The stream's task marks itself ended in the same step that reports auth-required, with no
    // await between, so on this test's one thread it has ended by the time the test sees it.
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    assert_eq!(tokens.calls_for("Alice"), 2);
    online.close();
}

#[tokio::test]
async fn hands_challenge_events_on_the_idle_stream_to_the_inbox_and_opens_accepted_games() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let challenge = json!({
        "type": "challenge",
        "challenge": {
            "id": "Chal1234",
            "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
            "destUser": { "id": "alice", "name": "Alice", "rating": 1650 },
            "variant": { "key": "standard", "name": "Standard" },
            "rated": false,
            "speed": "rapid",
            "timeControl": { "type": "clock", "limit": 600, "increment": 0 },
            "color": "random"
        },
        "compat": { "board": true }
    });
    sender.send(format!("{challenge}\n")).unwrap();
    until("challenge received", || {
        !emitted(&host, "challenge:received").is_empty()
    })
    .await;
    assert_eq!(emitted(&host, "challenge:received")[0]["id"], "Chal1234");
    assert_eq!(online.challenges().list().len(), 1);
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameStart", "game": { "gameId": "Chal1234", "speed": "rapid" } })
        ))
        .unwrap();
    fixture
        .requested("/api/board/game/stream/Chal1234", 1)
        .await;
    assert!(online.playing());
    // Accepted elsewhere, the challenge became this game: Lichess sends nothing else for it.
    assert!(online.challenges().list().is_empty());
    online.close();
}

/// A game that starts on the idle stream locks help as its event arrives: it was kept only once
/// the board had read its login, which lent help meanwhile, and never when that read failed.
/// A failed read has the windows check the games in progress.
#[tokio::test]
async fn a_game_starting_on_the_idle_stream_locks_help_at_once() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    let (release, gate) = watch::channel(false);
    tokens.set(
        "Alice",
        Script::Fail(gate, "The keychain is locked.".into()),
    );
    let before = tokens.calls_for("Alice");
    let sender = streams.lock().unwrap().clone().unwrap();
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameStart", "game": { "gameId": "Live1234", "speed": "rapid" } })
        ))
        .unwrap();
    until("the board reads the login", || {
        tokens.calls_for("Alice") > before
    })
    .await;
    assert_eq!(
        online.assistance(),
        Assistance::LiveGame,
        "while the login is read"
    );
    let changes = emitted(&host, "online:ongoing-changed").len();
    release.send(true).unwrap();
    until("the failed read asks for the games in progress", || {
        emitted(&host, "online:ongoing-changed").len() > changes
    })
    .await;
    assert_eq!(
        online.assistance(),
        Assistance::LiveGame,
        "after the read failed"
    );
    online.close();
}

/// A game opened from the idle stream and ended on its own stream lends help again: kept as
/// played elsewhere until the board had it, it stayed so after the board let it go.
#[tokio::test]
async fn a_game_opened_from_the_idle_stream_lends_help_once_it_ends() {
    type Slot = Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>>;
    let (events, game): (Slot, Slot) = (Arc::default(), Arc::default());
    let (events_slot, game_slot) = (Arc::clone(&events), Arc::clone(&game));
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *events_slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/board/game/stream/Live1234" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *game_slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let start = json!({ "type": "gameStart", "game": { "gameId": "Live1234", "speed": "rapid" } });
    let sender = events.lock().unwrap().clone().unwrap();
    sender.send(format!("{start}\n")).unwrap();
    fixture
        .requested("/api/board/game/stream/Live1234", 1)
        .await;
    assert_eq!(online.assistance(), Assistance::LiveGame);
    let over =
        json!({ "type": "gameState", "moves": "e2e4", "status": "resign", "winner": "black" });
    let board = game.lock().unwrap().clone().unwrap();
    board.send(format!("{over}\n")).unwrap();
    until("the game leaves the board", || !online.playing()).await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.cancel();
    online.close();
}

/// On the idle stream, a correspondence game or one the Board API cannot play only refreshes
/// the games in progress: neither opens on the board. A finish refreshes them too.
#[tokio::test]
async fn the_idle_stream_opens_only_live_games_the_board_can_play() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let changes = |host: &Recording| emitted(host, "online:ongoing-changed").len();
    let listed_only = [
        json!({ "gameId": "Corr1234", "speed": "correspondence", "compat": { "board": true } }),
        json!({ "gameId": "Else1234", "speed": "rapid", "compat": { "board": false } }),
        json!({ "gameId": "Both1234", "speed": "correspondence", "compat": { "board": false } }),
    ];
    for (index, game) in listed_only.iter().enumerate() {
        let start = json!({ "type": "gameStart", "game": game });
        sender.send(format!("{start}\n")).unwrap();
        until("the games in progress change", || changes(&host) > index).await;
    }
    let finish = json!({ "type": "gameFinish", "game": { "gameId": "Corr1234" } });
    sender.send(format!("{finish}\n")).unwrap();
    until("the finish changes them", || {
        changes(&host) > listed_only.len()
    })
    .await;
    assert!(!online.playing());
    let opened: Vec<String> = fixture
        .requests()
        .into_iter()
        .map(|seen| seen.path().to_string())
        .filter(|path| path.starts_with("/api/board/game/stream/"))
        .collect();
    assert!(opened.is_empty(), "{opened:?}");
    online.close();
}

/// A real-time game the Board API cannot play (bullet on the website) never opens here, but
/// locks assistance until it finishes, as a game on the board does: it once left the engine
/// lent all game long. A correspondence game locks nothing.
#[tokio::test]
async fn a_live_game_played_elsewhere_locks_assistance_until_it_finishes() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let changes = |host: &Recording| emitted(host, "online:ongoing-changed").len();
    let send = |event: Value| sender.send(format!("{event}\n")).unwrap();

    send(json!({ "type": "gameStart", "game":
        { "gameId": "Corr1234", "speed": "correspondence", "compat": { "board": false } } }));
    until("the correspondence game is listed", || changes(&host) > 0).await;
    assert_ne!(online.assistance(), Assistance::LiveGame);

    send(json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } }));
    until("the bullet game is listed", || changes(&host) > 1).await;
    assert_eq!(online.assistance(), Assistance::LiveGame);
    assert!(!online.playing(), "it does not open here");

    send(json!({ "type": "gameFinish", "game": { "gameId": "Else1234" } }));
    until("the finish is seen", || changes(&host) > 2).await;
    assert_ne!(online.assistance(), Assistance::LiveGame);
    online.close();
}

/// A bullet game the stream reports while a check of Lichess's games is on its way is still played
/// when the check answers without it: the check began first, so the game keeps assistance locked.
/// The check once replaced what the stream had said, and lent help in the middle of the game.
#[tokio::test]
async fn a_game_started_while_a_check_runs_stays_locked_after_it() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let (release, gate) = watch::channel(false);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let checking = online.clone();
    let check = tokio::spawn(async move { checking.resume().await });
    fixture.requested("/api/account/playing", 1).await;
    let start = json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } });
    sender.send(format!("{start}\n")).unwrap();
    until("the bullet game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    let _ = release.send(true);
    assert_eq!(check.await.unwrap().expect("the check"), None);
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

/// A seek's game that starts while a check for games runs stays on the board: the check's
/// answer, asked before the pairing, ended the session as it applied, closing the new game's
/// streams and lending help while it was played.
#[tokio::test]
async fn a_seeks_game_starting_during_a_check_stays_on_the_board() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let (release, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        ("GET", "/api/account/playing") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let seeking = online.clone();
    let seek = tokio::spawn(async move { seeking.start(&seek_options(None)).await });
    fixture.requested("/api/board/seek", 1).await;
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let checking = online.clone();
    let check = tokio::spawn(async move { checking.resume().await });
    fixture.requested("/api/account/playing", 1).await;
    let start = json!({ "type": "gameStart", "game": { "gameId": "Seek1234", "speed": "rapid" } });
    sender.send(format!("{start}\n")).unwrap();
    until("the seek's game opens", || online.playing()).await;
    let _ = release.send(true);
    let checked = check.await.unwrap();
    assert!(checked.is_err(), "{checked:?}");
    assert!(online.playing(), "the game stays on the board");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
    let _ = seek.await;
}

/// The engines follow the newest answer to whether help is blocked. A game's finish read "not
/// blocked" and its hook stalled; a check for games then began, which blocks help, and its hook
/// said so; the stalled hook finished last and lent the engines to reviews while help was blocked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stalled_assistance_update_never_overrides_a_newer_one() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let (release, gate) = watch::channel(false);
    let checks = Arc::new(AtomicUsize::new(0));
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        // The first check finds nothing; a later one waits, then finds a game.
        "/api/account/playing" if checks.fetch_add(1, Ordering::SeqCst) == 0 => {
            Reply::Json(200, json!({ "nowPlaying": [] }).to_string())
        }
        "/api/account/playing" => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Next1234", "fullId": "Next1234abcd",
                    "speed": "bullet", "compat": { "board": false } }] })
                .to_string(),
            )),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let send = |event: Value| sender.send(format!("{event}\n")).unwrap();
    send(json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } }));
    until("the bullet game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    // The hook the finish runs stalls until a later run reaches the hook (at most a while).
    let busy = Arc::new(AtomicBool::new(true));
    let stall = Arc::new(AtomicBool::new(true));
    let stalled = Arc::new(AtomicBool::new(false));
    let (entered_tx, entered) = std::sync::mpsc::channel::<()>();
    let (later_tx, later) = std::sync::mpsc::channel::<()>();
    let later = Mutex::new(later);
    let (seen, stalls, ended) = (Arc::clone(&busy), Arc::clone(&stall), Arc::clone(&stalled));
    online.set_state_hook(Arc::new(move |_, blocked| {
        if !blocked && stalls.swap(false, Ordering::SeqCst) {
            let _ = entered_tx.send(());
            let _ = later.lock().unwrap().recv_timeout(Duration::from_secs(2));
            seen.store(blocked, Ordering::SeqCst);
            ended.store(true, Ordering::SeqCst);
        } else {
            let _ = later_tx.send(());
            seen.store(blocked, Ordering::SeqCst);
        }
    }));
    send(json!({ "type": "gameFinish", "game": { "gameId": "Else1234" } }));
    tokio::task::spawn_blocking(move || entered.recv_timeout(Duration::from_secs(10)))
        .await
        .unwrap()
        .expect("the finish runs the hook");
    let checking = online.clone();
    let check = tokio::spawn(async move { checking.resume().await });
    fixture.requested("/api/account/playing", 2).await;
    until("the stalled hook ends", || stalled.load(Ordering::SeqCst)).await;
    // The check's own run comes after the stalled one, at once: not at its deadline, seconds on.
    tokio::time::timeout(
        Duration::from_secs(1),
        until("the engines stay blocked while the check runs", || {
            busy.load(Ordering::SeqCst)
        }),
    )
    .await
    .expect("the check's run follows the stalled one");
    let _ = release.send(true);
    assert_eq!(check.await.unwrap().expect("the check"), None);
    assert_eq!(online.assistance(), Assistance::LiveGame);
    assert!(
        busy.load(Ordering::SeqCst),
        "the engines stay with the newer game"
    );
    online.close();
}

/// A game played elsewhere whose finish went unheard (its account's stream gave way to another
/// account's) no longer locks assistance once a check of every account finds it over; a check
/// that still finds it keeps it locked.
#[tokio::test]
async fn a_check_of_every_account_settles_a_finish_that_went_unheard() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let playing = Arc::new(Mutex::new(json!([
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } }
    ])));
    let listed = Arc::clone(&playing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": listed.lock().unwrap().clone() }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let start = json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } });
    sender.send(format!("{start}\n")).unwrap();
    until("the bullet game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    online.ongoing().await.expect("still playing");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    *playing.lock().unwrap() = json!([]);
    online.ongoing().await.expect("over");
    assert_ne!(online.assistance(), Assistance::LiveGame);
    online.close();
}

/// A real-time game the Board API can play, on an account other than the board's, locks
/// assistance: only games it could not play were counted as played elsewhere, so with two
/// accounts each in a game, the board's game ending lent help during the other.
#[tokio::test]
async fn another_accounts_board_game_locks_assistance() {
    use kchess_contracts::types::Assistance;
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        "/api/account/playing" => {
            let games = if seen.header("Authorization") == Some("Bearer Bob-token") {
                json!([{ "gameId": "Bob12345", "speed": "rapid", "compat": { "board": true } }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": games }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    online.ongoing().await.expect("the games");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

/// A check whose answer lists no games at all (`nowPlaying` missing) settles nothing: read as no
/// games, it dropped a bullet game played elsewhere and lent help during it.
#[tokio::test]
async fn an_invalid_ongoing_answer_keeps_a_game_played_elsewhere() {
    use kchess_contracts::types::Assistance;
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({}).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let start = json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } });
    sender.send(format!("{start}\n")).unwrap();
    until("the bullet game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    assert!(online.ongoing().await.is_err(), "the answer is refused");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

type Senders = Arc<Mutex<Vec<tokio::sync::mpsc::UnboundedSender<String>>>>;

/// Serves each account's event stream, kept open by a sender kept per account (`Bob` or the
/// rest), and no game in progress; `bob` answers Bob's stream instead when given.
async fn two_accounts(bob: Option<Reply>) -> (fixtures::Fixture, Senders, Senders) {
    let (alice_streams, bob_streams): (Senders, Senders) = Default::default();
    let (alice_slot, bob_slot) = (Arc::clone(&alice_streams), Arc::clone(&bob_streams));
    let bob = Arc::new(Mutex::new(bob));
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let is_bob = seen.header("Authorization") == Some("Bearer Bob-token");
            if is_bob && let Some(reply) = bob.lock().unwrap().take() {
                return reply;
            }
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            if is_bob { &bob_slot } else { &alice_slot }
                .lock()
                .unwrap()
                .push(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    (fixture, alice_streams, bob_streams)
}

/// 2026-11-24: only the selected account's event stream was open, so a real-time game started on
/// another connected account (on the website, or a phone) went unseen while help was lent, until
/// a check of every account that the correspondence setting can turn off. Every connected
/// account's games are followed now, each account by one stream.
#[tokio::test]
async fn a_game_started_on_another_account_locks_help_at_once() {
    let (fixture, _alice, bob) = two_accounts(None).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    until("Bob's games are followed", || {
        !bob.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    let sender = bob.lock().unwrap()[0].clone();
    let game = json!({ "gameId": "Phone123", "speed": "rapid" });
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameStart", "game": game })
        ))
        .unwrap();
    until("the game on Bob locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    assert!(!online.playing(), "it is not opened on Alice's board");
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameFinish", "game": game })
        ))
        .unwrap();
    until("its end lends help again", || {
        online.assistance() == Assistance::Allowed
    })
    .await;
    let streams = |token: &str| {
        fixture
            .to("/api/stream/event")
            .iter()
            .filter(|seen| seen.header("Authorization") == Some(token))
            .count()
    };
    assert_eq!(
        streams("Bearer Alice-token"),
        1,
        "Alice's is the lobby's alone"
    );
    assert_eq!(streams("Bearer Bob-token"), 1);
    online.close();
}

/// An account whose event stream Lichess refuses (its login revoked) is followed by nothing:
/// help stays locked, as when the startup check cannot reach it, until a check of every account
/// follows it again.
#[tokio::test]
async fn an_account_whose_games_cannot_be_followed_keeps_help_locked() {
    let refused = Reply::Json(401, json!({ "error": "No such token" }).to_string());
    let (fixture, _alice, bob) = two_accounts(Some(refused)).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    until("Bob's refused stream locks help", || {
        online.assistance() == Assistance::Unverified
    })
    .await;
    online.ongoing().await.expect("the games in progress");
    until("Bob's games are followed again", || {
        !bob.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.close();
}

/// A check of every account that began first and answers last, from before a bullet game
/// began, leaves the game a later check found locked: two windows checking at once once let the
/// older empty answer lend help in the middle of the game.
#[tokio::test]
async fn an_older_check_answering_last_keeps_a_game_a_newer_one_found() {
    use kchess_contracts::types::Assistance;
    let (release, gate) = watch::channel(false);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => {
            if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                Reply::Gated(
                    gate.clone(),
                    Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
                )
            } else {
                Reply::Json(
                    200,
                    json!({ "nowPlaying": [
                        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } }
                    ] })
                    .to_string(),
                )
            }
        }
        _ => Reply::Hang,
    })
    .await;
    let (_host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &_host, &store, &tokens);
    let older = tokio::spawn({
        let online = online.clone();
        async move { online.ongoing().await }
    });
    fixture.requested("/api/account/playing", 1).await;
    online.ongoing().await.expect("the newer check");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    let _ = release.send(true);
    older.await.unwrap().expect("the older check");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

/// The start of the game a challenge asked for reaches the window once, however often the
/// event stream repeats it.
#[tokio::test]
async fn an_accepted_challenge_is_announced_once() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "Chal1234", "url": "https://lichess.org/Chal1234" }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let options = OnlineOptions {
        minutes: 3,
        ..seek_options(Some("Bob"))
    };
    online.start(&options).await.unwrap();
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let start = json!({ "type": "gameStart", "game": { "gameId": "Chal1234", "speed": "blitz" } });
    let starts = |host: &Recording| {
        emitted(host, "online:event")
            .iter()
            .filter(|event| event["type"] == "gameStart")
            .count()
    };
    sender.send(format!("{start}\n")).unwrap();
    until("the start reaches the window", || starts(&host) == 1).await;
    fixture
        .requested("/api/board/game/stream/Chal1234", 1)
        .await;
    // Repeated, then a finish that arrives after it.
    sender.send(format!("{start}\n")).unwrap();
    let finish = json!({
        "type": "gameFinish",
        "game": { "gameId": "Chal1234", "status": { "name": "resign" }, "winner": "black" }
    });
    sender.send(format!("{finish}\n")).unwrap();
    until("the finish reaches the window", || {
        emitted(&host, "online:event")
            .iter()
            .any(|event| event["type"] == "gameFinish")
    })
    .await;
    assert_eq!(starts(&host), 1);
    online.cancel();
    online.close();
}

/// A game against Lichess's computer is asked for as its own challenge, with its level and
/// never rated, and comes to the board when the event stream starts it. A correspondence one
/// asks for days a move instead of a clock.
#[tokio::test]
async fn a_game_against_the_computer_starts_from_the_event_stream() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        ("POST", "/api/challenge/ai") => Reply::Json(
            201,
            json!({ "id": "AiGame12", "speed": "rapid", "rated": false, "player": "white",
                    "fullId": "AiGame12abcd" })
            .to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let options = OnlineOptions {
        rated: true,
        color: ChallengeColor::White,
        variant: Some(Variant::Atomic),
        ai_level: Some(5),
        ..seek_options(None)
    };
    let started = online.start(&options).await.unwrap();
    assert_eq!(started.id.as_deref(), Some("AiGame12"));
    let asked = fixture.to("/api/challenge/ai");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].header("Authorization"), Some("Bearer Alice-token"));
    assert_eq!(
        form(&asked[0]),
        [
            ("level", "5"),
            ("clock.limit", "600"),
            ("clock.increment", "0"),
            ("color", "white"),
            ("variant", "atomic"),
        ]
        .map(|(key, value)| (key.to_string(), value.to_string()))
    );
    assert!(fixture.to("/api/board/seek").is_empty());
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let start = json!({ "type": "gameStart", "game": { "gameId": "AiGame12", "speed": "rapid" } });
    sender.send(format!("{start}\n")).unwrap();
    fixture
        .requested("/api/board/game/stream/AiGame12", 1)
        .await;
    assert!(online.playing());
    online.cancel();
    online.close();

    // A fresh session: the game just started stays this one's to reconnect to.
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let by_post = OnlineOptions {
        days: Some(3),
        ..options
    };
    online.start(&by_post).await.unwrap();
    let asked = fixture.to("/api/challenge/ai");
    assert_eq!(field(&asked[1], "days").as_deref(), Some("3"));
    assert_eq!(field(&asked[1], "clock.limit"), None);
    online.close();
}

/// A game against the computer from a set-up position starts even when asked rated: it is never
/// rated, and the position was once refused as a rated game's.
#[tokio::test]
async fn a_game_against_the_computer_from_a_position_is_not_refused_as_rated() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/ai") => {
            Reply::Json(201, json!({ "id": "AiGame12", "rated": false }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let fen = "8/8/8/4k3/8/8/4P3/4K3 w - - 0 1";
    let options = OnlineOptions {
        rated: true,
        fen: Some(fen.into()),
        ai_level: Some(1),
        ..seek_options(None)
    };
    online.start(&options).await.unwrap();
    let asked = fixture.to("/api/challenge/ai");
    assert_eq!(field(&asked[0], "fen").as_deref(), Some(fen));
    assert_eq!(field(&asked[0], "rated"), None);
    online.cancel();
    online.close();
}

/// A game against the computer that Lichess creates after its start was cancelled is aborted:
/// it once came back with nobody to play it, its clock running on Lichess.
#[tokio::test]
async fn a_game_against_the_computer_created_after_the_cancel_is_aborted() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/ai") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                201,
                json!({ "id": "AiGame12", "speed": "rapid", "rated": false }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let options = OnlineOptions {
        ai_level: Some(2),
        ..seek_options(None)
    };
    let result = tokio::spawn(async move { starting.start(&options).await });
    fixture.requested("/api/challenge/ai", 1).await;
    online.cancel();
    let _ = gate_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(outcome.as_ref().is_err_and(|cause| cause.aborted));
    fixture.requested("/api/challenge/AiGame12/cancel", 1).await;
    assert_eq!(fixture.to("/api/challenge/ai").len(), 1);
    online.close();
}

#[tokio::test]
async fn accepts_a_challenge_as_its_account_and_opens_the_game_at_once() {
    let fixture = serve(|seen| match seen.path() {
        "/api/challenge/Chal1234/accept" => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.accept_challenge(&incoming(json!({}))).await.unwrap();
    assert_eq!(fixture.to("/api/challenge/Chal1234/accept").len(), 1);
    assert!(online.playing());
    online.cancel();
    online.close();
}

/// Bob accepts a challenge while Alice's game starts: when the acceptance answers, Alice's game
/// stays on the board, and Bob's, accepted, locks help as a game played elsewhere. Bob's
/// acceptance took the board from Alice's game, with her clock running.
#[tokio::test]
async fn a_challenge_accepted_as_another_game_took_the_board_leaves_it_there() {
    use kchess_contracts::types::Assistance;
    let (gate, gated) = tokio::sync::watch::channel(false);
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/challenge/Chal1234/accept" => Reply::Gated(
            gated.clone(),
            Box::new(Reply::Json(200, json!({ "ok": true }).to_string())),
        ),
        "/api/stream/event" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Alice123", "speed": "rapid" }] }).to_string(),
            )
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let accepting = tokio::spawn({
        let online = online.clone();
        async move {
            online
                .accept_challenge(&incoming(json!({ "account": "Bob" })))
                .await
        }
    });
    fixture.requested("/api/challenge/Chal1234/accept", 1).await;
    let resumed = online.resume().await.unwrap();
    assert_eq!(resumed.map(|found| found.id), Some("Alice123".to_string()));
    gate.send(true).unwrap();
    let accepted = accepting.await.unwrap();
    assert!(accepted.is_err(), "the board was taken");
    assert_eq!(
        fixture.to("/api/board/game/stream/Chal1234").len(),
        0,
        "Bob's game is not opened over Alice's"
    );
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let finish = json!({ "type": "gameFinish", "game": { "gameId": "Alice123" } });
    sender.send(format!("{finish}\n")).unwrap();
    until("Alice's game ends", || !online.playing()).await;
    assert_eq!(online.assistance(), Assistance::LiveGame, "Bob's game");
    online.close();
}

#[tokio::test]
async fn accepting_a_correspondence_challenge_leaves_the_board_alone() {
    let fixture = serve(|seen| match seen.path() {
        "/api/challenge/Chal1234/accept" => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .accept_challenge(&incoming(json!({ "correspondence": true })))
        .await
        .unwrap();
    assert!(!online.playing());
    until("ongoing changed", || {
        !emitted(&host, "online:ongoing-changed").is_empty()
    })
    .await;
    online.close();
}

#[tokio::test]
async fn declines_with_a_reason_and_refuses_a_second_live_game() {
    let (_host, fixture, online) = playing(|seen| {
        (seen.method == "POST").then(|| Reply::Json(200, json!({ "ok": true }).to_string()))
    })
    .await;
    let refused = online.accept_challenge(&incoming(json!({}))).await;
    assert!(refused.unwrap_err().message.contains("Finish the game"));
    online
        .decline_challenge(&incoming(json!({})), "later")
        .await
        .unwrap();
    let declines = fixture.to("/api/challenge/Chal1234/decline");
    assert_eq!(declines.len(), 1);
    assert_eq!(field(&declines[0], "reason").as_deref(), Some("later"));
    online.cancel();
    online.close();
}

#[tokio::test]
async fn creates_correspondence_challenges_without_waiting_on_a_stream() {
    let fixture = serve(|seen| match seen.path() {
        "/api/challenge/Bob" => Reply::Json(
            200,
            json!({ "id": "Corr5678", "url": "https://lichess.org/Corr5678" }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let mut options = seek_options(Some("Bob"));
    options.minutes = 0;
    options.days = Some(3);
    options.variant = Some(Variant::Chess960);
    let result = online.start(&options).await.unwrap();
    crate::support::wire::assert_wire("startOnline.correspondence", &result);
    assert_eq!(result.id.as_deref(), Some("Corr5678"));
    assert_eq!(result.correspondence, Some(true));
    let posted = fixture.to("/api/challenge/Bob");
    assert_eq!(field(&posted[0], "days").as_deref(), Some("3"));
    assert_eq!(field(&posted[0], "variant").as_deref(), Some("chess960"));
    assert!(fixture.to("/api/stream/event").is_empty());
}

#[tokio::test]
async fn refuses_a_rated_or_public_game_from_a_set_up_position() {
    let fixture = serve(|_| Reply::Hang).await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    let rated = OnlineOptions {
        color: ChallengeColor::White,
        rated: true,
        fen: Some(fen.into()),
        ..seek_options(Some("Bob"))
    };
    let casual_public = OnlineOptions {
        color: ChallengeColor::White,
        fen: Some(fen.into()),
        ..seek_options(None)
    };
    assert!(
        online
            .start(&rated)
            .await
            .unwrap_err()
            .message
            .contains("casual challenge")
    );
    assert!(
        online
            .start(&casual_public)
            .await
            .unwrap_err()
            .message
            .contains("casual challenge")
    );
    online.close();
}

/* ── Recovery, ownership and duplicate scenarios ─────────── */

#[tokio::test]
async fn a_move_is_sent_once_and_a_failure_is_not_retried() {
    let (_host, fixture, online) = playing(|seen| {
        (seen.method == "POST" && seen.path().ends_with("/move/e2e4"))
            .then(|| Reply::Json(503, json!({ "error": "unavailable" }).to_string()))
    })
    .await;
    let outcome = online.move_uci("AbCd1234", "e2e4").await;
    assert!(outcome.is_err());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        fixture.to("/api/board/game/AbCd1234/move/e2e4").len(),
        1,
        "one attempt"
    );
    assert!(
        online.playing(),
        "a failed move keeps the game on the board"
    );
    online.cancel();
    online.close();
}

/// Two windows send a move for the same position: while the first is unanswered the second is
/// refused, never sent, so it cannot land on the position after the opponent replies.
#[tokio::test]
async fn a_second_move_is_refused_while_the_first_is_unanswered() {
    let (_host, fixture, online) = playing(|seen| match seen.method.as_str() {
        "POST" if seen.path().ends_with("/move/e2e4") => Some(Reply::Hang),
        "POST" if seen.path().contains("/move/") => {
            Some(Reply::Json(200, json!({ "ok": true }).to_string()))
        }
        _ => None,
    })
    .await;
    let first = tokio::spawn({
        let online = online.clone();
        async move { online.move_uci("AbCd1234", "e2e4").await }
    });
    fixture
        .requested("/api/board/game/AbCd1234/move/e2e4", 1)
        .await;
    let second = online.move_uci("AbCd1234", "d2d4").await;
    assert!(second.unwrap_err().message.contains("already being sent"));
    assert!(
        fixture.to("/api/board/game/AbCd1234/move/d2d4").is_empty(),
        "the second move never reaches Lichess"
    );
    first.abort();
    let _ = first.await;
    let third = online.move_uci("AbCd1234", "g1f3").await;
    assert!(
        third.is_ok(),
        "a dropped call releases the guard: {third:?}"
    );
    online.cancel();
    online.close();
}

#[tokio::test]
async fn a_live_game_is_not_replaced_by_opening_another_game() {
    let (_host, _fixture, online) = playing(|_| None).await;
    let other = online.open("Alice", "Other123").await;
    assert!(other.unwrap_err().message.contains("Finish the live game"));
    online.cancel();
    online.close();
}

/// A real-time game left by a cancelled session stays protected; opening another game must not
/// take its protection over, or that game finishing would allow assistance in the first.
#[tokio::test]
async fn a_protected_game_is_not_replaced_by_opening_another_game() {
    let (_host, _fixture, online) = playing(|_| None).await;
    online.cancel();
    assert!(online.playing(), "the left game stays protected");
    let other = online.open("Alice", "Corr1234").await;
    assert!(
        other
            .unwrap_err()
            .message
            .contains("Reconnect to your current game")
    );
    assert!(online.assistance_blocked());
    online.close();
}

#[tokio::test]
async fn a_dropped_game_stream_reconnects_and_keeps_the_game() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&attempts);
    let fixture = serve(move |seen| match seen.path() {
        "/api/board/game/stream/AbCd1234" => {
            let attempt = counter.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                // The first stream ends straight away; the reconnect is the live one.
                Reply::Text(200, "application/x-ndjson", String::new())
            } else {
                Reply::Hang
            }
        }
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.resume().await.unwrap();
    until("reconnected", || attempts.load(Ordering::SeqCst) >= 2).await;
    assert!(online.playing());
    assert!(has_state(&host, "reconnecting", "AbCd1234"));
    online.cancel();
    online.close();
}

#[tokio::test]
async fn a_tournament_join_and_withdrawal_use_the_accounts_login() {
    let fixture = serve(|seen| match seen.path() {
        "/api/tournament/Abcd1234/join" => Reply::Json(200, json!({ "ok": true }).to_string()),
        "/api/tournament/Abcd1234/withdraw" => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let lichess = {
        let client = LichessClient::with_base(&fixture.base, policy(&host));
        Arc::new(Lichess::new(
            client,
            capabilities_for(&host),
            Arc::clone(&store) as Arc<dyn kchess_core_lichess::lichess::accounts::LichessStore>,
            Arc::clone(&tokens) as Arc<dyn TokenSource>,
            Arc::clone(&host) as Arc<dyn Host>,
        ))
    };
    let joined = kchess_core_lichess::lichess::tournaments::join_tournament(
        &lichess,
        TournamentSystem::Arena,
        "Abcd1234",
        "Alice",
        Some("secret"),
        Some("kc-club"),
    )
    .await
    .unwrap();
    assert!(matches!(
        joined,
        kchess_core_lichess::lichess::accounts::Reply::Done(())
    ));
    let posted = fixture.to("/api/tournament/Abcd1234/join");
    assert_eq!(field(&posted[0], "password").as_deref(), Some("secret"));
    assert_eq!(field(&posted[0], "pairMeAsap").as_deref(), Some("true"));
    // A team battle is joined with a team: Lichess refuses a first join without one.
    assert_eq!(field(&posted[0], "team").as_deref(), Some("kc-club"));
    assert_eq!(
        posted[0].header("Authorization"),
        Some("Bearer Alice-token")
    );
    let left = kchess_core_lichess::lichess::tournaments::leave_tournament(
        &lichess,
        TournamentSystem::Arena,
        "Abcd1234",
        "Alice",
    )
    .await
    .unwrap();
    assert!(matches!(
        left,
        kchess_core_lichess::lichess::accounts::Reply::Done(())
    ));
    assert_eq!(fixture.to("/api/tournament/Abcd1234/withdraw").len(), 1);
}

/// A malformed record on the idle event stream is reported as it arrives: the stream counts as
/// interrupted and the lobby says so while the stream is still open, as the event stream
/// did when its line callback failed.
#[tokio::test]
async fn a_malformed_line_on_the_event_stream_is_reported_as_it_arrives() {
    let (lines_tx, lines_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mut lines = Some(lines_rx);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => match lines.take() {
            Some(open) => Reply::Stream(open),
            None => refuse(seen),
        },
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    lines_tx
        .send("{\"type\": \"challenge\", \"challenge\": \n".to_string())
        .expect("the stream is open");
    until("the malformed record interrupts the stream", || {
        emitted(&host, "online:lobby").iter().any(|state| {
            state["phase"] == "reconnecting"
                && state["message"] == "Connection interrupted. Reconnecting…"
        })
    })
    .await;
    drop(lines_tx);
    online.close();
}

/// A record the checks refuse, replayed by Lichess on every connect, used to count as progress:
/// the stream reconnected about once a second forever instead of backing off and giving up.
#[tokio::test]
async fn a_refused_record_on_every_connect_backs_off_instead_of_reconnecting_each_second() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&attempts);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            counter.fetch_add(1, Ordering::SeqCst);
            Reply::Text(200, "application/x-ndjson", "not a record\n".to_string())
        }
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let backoff = Backoff {
        first: Duration::from_millis(50),
        most: Duration::from_secs(15),
    };
    let online = session_with(&fixture.base, &host, &store, &tokens, backoff);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    // Backing off: connects at 0, 100 and 300 ms, then 700 ms. Every 100 ms would be five by now.
    tokio::time::sleep(Duration::from_millis(450)).await;
    let seen = attempts.load(Ordering::SeqCst);
    assert!(seen <= 3, "reconnected {seen} times in 450 ms");
    online.close();
}

/// The event stream of an account with no challenges or games carries only Lichess's
/// keep-alive blank lines, and the network drops it every few hours. Only an event used to count
/// as progress, so seven such drops, however far apart, ended the stream for good: challenges
/// stopped arriving until KChess restarted.
#[tokio::test]
async fn a_quiet_event_stream_that_kept_alive_reconnects_after_every_drop() {
    const CONNECTIONS: usize = 10;
    let (senders, mut connections): (Vec<_>, VecDeque<_>) = (0..CONNECTIONS)
        .map(|_| tokio::sync::mpsc::unbounded_channel::<String>())
        .unzip();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => connections.pop_front().map_or(Reply::Hang, Reply::Stream),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let backoff = Backoff {
        first: Duration::from_millis(1),
        most: Duration::from_millis(5),
    };
    let online = session_with(&fixture.base, &host, &store, &tokens, backoff);
    online.stay_connected("Alice");
    for (connection, keep_alive) in senders.into_iter().enumerate() {
        fixture.requested("/api/stream/event", connection + 1).await;
        keep_alive
            .send("\n".to_string())
            .expect("the stream is open");
        // The connection drops after its keep-alive.
        drop(keep_alive);
    }
    fixture
        .requested("/api/stream/event", CONNECTIONS + 1)
        .await;
    let lobby = emitted(&host, "online:lobby");
    assert!(
        lobby.iter().all(|state| state["phase"] != "disconnected"),
        "the stream gave up: {lobby:?}"
    );
    online.close();
}

/// Waits for the challenge listing `ongoing` started in the background to end.
async fn challenges_listed(online: &OnlineSession) {
    crate::support::until("the challenge listing ends", || !online.lists_challenges()).await;
}

/// Challenges sent to a connected account whose event stream is not open reached no inbox: the
/// ongoing refresh lists them (`GET /api/challenge`) for every account but the one streaming, and a
/// later listing without one removes it.
#[tokio::test]
async fn lists_the_challenges_of_accounts_without_an_open_event_stream() {
    let pending = Arc::new(Mutex::new(true));
    let listing = Arc::clone(&pending);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        "/api/challenge" => {
            let challenge = json!({
                "id": "BobChal1",
                "url": "https://lichess.org/BobChal1",
                "status": "created",
                "challenger": { "id": "carol", "name": "Carol", "rating": 1800 },
                "destUser": { "id": "bob", "name": "Bob", "rating": 1700 },
                "variant": { "key": "standard", "name": "Standard" },
                "rated": true,
                "speed": "bullet",
                "timeControl": { "type": "clock", "limit": 60, "increment": 0 },
                "color": "random",
                "perf": { "name": "Bullet" },
                "direction": "in",
            });
            let incoming = if *listing.lock().unwrap() {
                vec![challenge]
            } else {
                vec![]
            };
            Reply::Json(200, json!({ "in": incoming, "out": [] }).to_string())
        }
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;

    online.ongoing().await.unwrap();
    challenges_listed(&online).await;
    let calls = fixture.to("/api/challenge");
    assert_eq!(
        calls.len(),
        1,
        "only the account without a stream is listed"
    );
    assert_eq!(calls[0].header("Authorization"), Some("Bearer Bob-token"));
    let inbox = online.challenges().list();
    // The time it arrived is the clock's: an integer, recorded as 0.
    let mut shown = serde_json::to_value(&inbox).unwrap();
    assert!(shown[0]["receivedAt"].is_i64());
    shown[0]["receivedAt"] = json!(0);
    crate::support::wire::assert_wire("challenges.listed", &shown);
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].account, "Bob");
    assert_eq!(inbox[0].opponent.name, "Carol");
    assert!(!inbox[0].playable, "bullet is off the Board API");
    assert_eq!(emitted(&host, "challenge:received").len(), 1);

    // Listed again: not announced again.
    online.ongoing().await.unwrap();
    challenges_listed(&online).await;
    assert_eq!(emitted(&host, "challenge:received").len(), 1);

    // Answered elsewhere: gone from the next listing, gone from the inbox.
    *pending.lock().unwrap() = false;
    online.ongoing().await.unwrap();
    challenges_listed(&online).await;
    assert!(online.challenges().list().is_empty());
    online.close();
}

/// A challenge listing Lichess refuses leaves the inbox as it was and is logged with its account.
#[tokio::test]
async fn a_refused_challenge_listing_is_logged() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        "/api/challenge" => Reply::Json(400, json!({ "error": "Not now" }).to_string()),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    online.ongoing().await.unwrap();
    challenges_listed(&online).await;
    assert_eq!(fixture.to("/api/challenge").len(), 1);
    assert!(online.challenges().list().is_empty());
    assert!(
        host.logged().contains("Could not load challenges: Bob"),
        "{}",
        host.logged()
    );
    online.close();
}

/// The ongoing games answer at once while Lichess takes its time to list the challenges, which
/// go on in the background and reach the app as events: the games waited for the listing, for the
/// request's whole deadline when it hung (the online play wire test took 30 s for it).
#[tokio::test]
async fn the_ongoing_games_answer_without_waiting_for_the_challenge_listing() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" | "/api/challenge" => Reply::Hang,
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    // Well inside the requests' own deadline (5 s in these tests), which the games waited for.
    let answered = tokio::time::timeout(Duration::from_secs(2), online.ongoing()).await;
    assert!(
        matches!(answered, Ok(Ok(_))),
        "the games answer while the listing hangs"
    );
    fixture.requested("/api/challenge", 1).await;
    assert!(
        online.lists_challenges(),
        "the listing goes on after the games answered"
    );
    online.close();
}

/// The game's own stream ending it (its final state) frees the board and the engines then, not
/// at some later report.
#[tokio::test]
async fn a_game_ended_on_its_own_stream_frees_the_board_and_engines() {
    let game: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&game);
    let (host, fixture, online) = playing(move |seen| match seen.path() {
        "/api/board/game/stream/AbCd1234" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Some(Reply::Stream(rx))
        }
        _ => None,
    })
    .await;
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let seen = Arc::clone(&busy);
    online.set_state_hook(Arc::new(move |_, blocked| {
        seen.store(blocked, std::sync::atomic::Ordering::SeqCst);
    }));
    fixture
        .requested("/api/board/game/stream/AbCd1234", 1)
        .await;
    let sender = game.lock().unwrap().clone().unwrap();
    let over =
        json!({ "type": "gameState", "moves": "e2e4", "status": "resign", "winner": "black" });
    sender.send(format!("{over}\n")).unwrap();
    until("the final state to reach the window", || {
        emitted(&host, "online:event")
            .iter()
            .any(|event| event["type"] == "gameState" && event["status"] == "resign")
    })
    .await;
    assert!(!online.playing());
    assert!(!busy.load(std::sync::atomic::Ordering::SeqCst));
    online.cancel();
    online.close();
}

/// The engines' busy state (which pauses reviews during a live game) was taken only from the
/// next state report, and a game that ended reported none: reviews stayed paused after it.
#[tokio::test]
async fn a_finished_game_frees_the_engines_at_once() {
    let events: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&events);
    let (host, fixture, online) = playing(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Some(Reply::Stream(rx))
        }
        _ => None,
    })
    .await;
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let seen = Arc::clone(&busy);
    online.set_state_hook(Arc::new(move |_, blocked| {
        seen.store(blocked, std::sync::atomic::Ordering::SeqCst);
    }));
    fixture.requested("/api/stream/event", 1).await;
    let sender = events.lock().unwrap().clone().unwrap();
    let finish = json!({
        "type": "gameFinish",
        "game": { "gameId": "AbCd1234", "status": { "name": "resign" }, "winner": "black" }
    });
    sender.send(format!("{finish}\n")).unwrap();
    // Free by the time the window hears of the finish, not at some later report (the silent
    // game stream reports reconnecting only seconds later).
    until("the finish to reach the window", || {
        emitted(&host, "online:event")
            .iter()
            .any(|event| event["type"] == "gameFinish")
    })
    .await;
    assert!(!busy.load(std::sync::atomic::Ordering::SeqCst));
    online.cancel();
    online.close();
}

/// Lichess's account stream can say a game finished before the game's own stream does. The
/// window shows Rematch and New opponent on that `gameFinish`, so the session must end the game
/// then too: a New opponent clicked at once was refused with "Reconnect to your current game
/// before finding another" (the app's `e2e::live_game::new_opponent_seeks_the_same_game_against_anyone`
/// failed this way in CI).
#[tokio::test]
async fn a_game_finished_on_the_account_stream_ends_the_live_game() {
    let events: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&events);
    let (host, fixture, online) = playing(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Some(Reply::Stream(rx))
        }
        // The game's own stream says nothing more: its final state is late.
        _ => None,
    })
    .await;
    fixture.requested("/api/stream/event", 1).await;
    let sender = events.lock().unwrap().clone().unwrap();
    let finish = json!({
        "type": "gameFinish",
        "game": { "gameId": "AbCd1234", "status": { "name": "resign" }, "winner": "black" }
    });
    sender.send(format!("{finish}\n")).unwrap();
    until("the finish to reach the window", || {
        emitted(&host, "online:event")
            .iter()
            .any(|event| event["type"] == "gameFinish")
    })
    .await;
    assert!(
        !online.playing(),
        "the finished game no longer blocks a new one"
    );
    online.cancel();
    online.close();
}

/// A correspondence reply is bound to the game's turn when it was confirmed: once the game has
/// moved on, even round to the same position on the account's move again (Nf3 Nf6 Ng1 Ng8), the
/// reply is refused, not played on the later turn. The reply for the turn the game is at goes,
/// once.
#[tokio::test]
async fn a_correspondence_reply_is_refused_once_its_turn_has_passed() {
    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let moves = Arc::new(Mutex::new(String::new()));
    let played = Arc::clone(&moves);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{
                "gameId": "Corr1234",
                "fen": START.split(' ').next().unwrap(),
                "isMyTurn": true,
                "speed": "correspondence",
            }] })
            .to_string(),
        ),
        ("GET", "/api/board/game/stream/Corr1234") => {
            let full = json!({
                "type": "gameFull",
                "id": "Corr1234",
                "white": {},
                "black": {},
                "speed": "correspondence",
                "state": {
                    "type": "gameState",
                    "moves": played.lock().unwrap().clone(),
                    "status": "started",
                },
            });
            Reply::Json(200, format!("{full}\n"))
        }
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let plies = online
        .correspondence_turn("Alice", "Corr1234", START)
        .await
        .expect("the game is on Alice's move");
    assert_eq!(plies, 0);
    *moves.lock().unwrap() = "g1f3 g8f6 f3g1 f6g8".to_string();
    let refused = online
        .move_correspondence("Alice", "Corr1234", START, plies, "e2e4")
        .await
        .expect_err("a reply to a turn that has passed");
    assert_eq!(
        refused.message,
        "The game has moved on. Open it to see where it stands."
    );
    let sent = "/api/board/game/Corr1234/move/e2e4";
    assert!(fixture.to(sent).is_empty());
    let plies = online
        .correspondence_turn("Alice", "Corr1234", START)
        .await
        .expect("on Alice's move again");
    assert_eq!(plies, 4);
    online
        .move_correspondence("Alice", "Corr1234", START, plies, "e2e4")
        .await
        .expect("the reply for this turn");
    assert_eq!(fixture.to(sent).len(), 1);
    online.close();
}
