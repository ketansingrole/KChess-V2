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

/* ── Recovery, ownership and duplicate scenarios ─────────── */

/// Waits for the challenge listing `ongoing` started in the background to end.
async fn challenges_listed(online: &OnlineSession) {
    crate::support::until("the challenge listing ends", || !online.lists_challenges()).await;
}

