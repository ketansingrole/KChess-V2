//! Lichess request admission and accounting.
//!
//! Admission: at most two requests are in flight, interactive requests (game moves and their
//! resign/abort/draw/takeback family) go before the rest, a 429 starts a cooldown that the next
//! request waits out (`Retry-After`, capped at 5 minutes, 60 seconds when absent) without holding
//! a lane, and that interactive requests wait out only when one of them was refused, a request
//! that is not a stream has its deadline to answer, and game exports hold a lane of their own
//! until their body is read, cancelled or fails. Nothing here retries: an ambiguous mutation is
//! never replayed. The caller says which [`Lane`] a request belongs to.
//!
//! Accounting: each request and the bytes of its body are counted against the account and kind
//! of its [`Usage`], through its [`Meter`]. Traffic from an account whose epoch moved
//! on (logout, removal, clearing) is not counted.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use futures_util::{Stream, TryStreamExt};
use kchess_contracts::types::UsageKind;
use reqwest::header::HeaderMap;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::host::{Host, Level};
use crate::usage::{Meter, Unmetered};
use kchess_contracts::error::{CoreError, ErrorKind, Result};

/// A request may take this long to answer (its headers, and its body unless it is a stream).
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const ORDINARY_AT_ONCE: usize = 1;
const ACTIONS_BESIDE: usize = 1;
const LOOKUPS_AT_ONCE: usize = 1;
const MAX_PICTURES: usize = 8;
const MAX_WAITING: usize = 500;
const DEFAULT_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_COOLDOWN: Duration = Duration::from_secs(300);
const RESENDS: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(1)];
/// The shortest cooldown: `Retry-After: 0` must not let a refused burst repeat at once.
const MIN_COOLDOWN: Duration = Duration::from_secs(1);

/// Which kind of request this is: how it is admitted and how long its answer may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum Lane {
    /// A game action (move, resign, abort, takeback, draw, claim, berserk) or a sign-out's revoke:
    /// it goes beside the ordinary request, and waits out only a cooldown its kind caused.
    Interactive,
    /// An ordinary request, answered within the deadline.
    Background,
    /// A game export: one at a time, its body read without a deadline.
    Export,
    /// A long body read as it arrives, without a deadline.
    Feed,
    /// A live stream (events, games, seeks, TV feeds): no deadline, and an uncompressed body,
    /// since a compressor on the way would buffer the lines until it had a block.
    Live,
    /// An engine provider's long poll for work, or its analysis streamed up as it goes: Lichess
    /// answers once the request or the search ends, so neither the headers nor the body have a
    /// deadline. Its own cancellation ends it.
    Provide,
}

impl Lane {
    fn interactive(self) -> bool {
        self == Lane::Interactive
    }

    /// Whether the body is read without the request deadline.
    pub(crate) fn streamed(self) -> bool {
        matches!(self, Lane::Export | Lane::Feed | Lane::Live | Lane::Provide)
    }

    fn keeps_its_place_while_read(self) -> bool {
        matches!(self, Lane::Interactive | Lane::Background | Lane::Feed)
    }

    fn takes_a_place(self) -> bool {
        !matches!(self, Lane::Live | Lane::Provide)
    }
}

/// Who a request is counted against: the account (lowercase), the kind, and the account's epoch
/// when the work started.
#[derive(Clone, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct Usage {
    pub account: String,
    pub kind: UsageKind,
    pub epoch: u64,
}

/// A permit of the interactive/background lanes, from the moment it is queued; returned to the
/// pool (or taken out of the queue) when dropped, including by a caller dropped mid-admission.
struct Slot {
    policy: Arc<Policy>,
    id: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut lanes = lock(&self.policy.lanes);
        if let Some(ordinary) = lanes.running.remove(&self.id) {
            lanes.active -= 1;
            lanes.ordinary_active -= usize::from(ordinary);
        } else if let Some(at) = lanes.waiting.iter().position(|waiter| waiter.id == self.id) {
            lanes.waiting.remove(at);
        }
        pump(&mut lanes);
    }
}

struct Waiter {
    id: u64,
    priority: u8,
    start: oneshot::Sender<()>,
}

#[derive(Default)]
struct Lanes {
    /// How many requests run at once.
    max_ordinary: usize,
    max_actions: usize,
    active: usize,
    ordinary_active: usize,
    running: HashMap<u64, bool>,
    waiting: Vec<Waiter>,
    next: u64,
    bulk_active: bool,
    bulk_waiting: VecDeque<(u64, oneshot::Sender<()>)>,
}

/// Hands the freed slots to the highest-priority waiters (stable among equal priorities).
fn pump(lanes: &mut Lanes) {
    lanes.waiting.sort_by_key(|a| std::cmp::Reverse(a.priority));
    let mut next = 0;
    while next < lanes.waiting.len() {
        let ordinary = lanes.waiting[next].priority < ACTION;
        let free = if ordinary {
            lanes.ordinary_active < lanes.max_ordinary
        } else {
            lanes.active - lanes.ordinary_active < lanes.max_actions
        };
        if !free {
            next += 1;
            continue;
        }
        let waiter = lanes.waiting.remove(next);
        lanes.active += 1;
        lanes.ordinary_active += usize::from(ordinary);
        lanes.running.insert(waiter.id, ordinary);
        if waiter.start.send(()).is_err() {
            // The waiter gave up while it was being started: the slot is not used.
            lanes.running.remove(&waiter.id);
            lanes.active -= 1;
            lanes.ordinary_active -= usize::from(ordinary);
        }
    }
}

const ACTION: u8 = 2;

/// A place in the bulk lane's queue until it is answered.
struct BulkWait<'a> {
    policy: &'a Arc<Policy>,
    id: u64,
    armed: bool,
}

impl Drop for BulkWait<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut lanes = lock(&self.policy.lanes);
        if let Some(at) = lanes
            .bulk_waiting
            .iter()
            .position(|(waiter, _)| *waiter == self.id)
        {
            lanes.bulk_waiting.remove(at);
        } else {
            // The lane was handed over before the wait ended.
            drop(lanes);
            self.policy.release_bulk();
        }
    }
}

pub struct BulkHold {
    policy: Arc<Policy>,
}

impl std::fmt::Debug for BulkHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BulkHold")
    }
}

impl Drop for BulkHold {
    fn drop(&mut self) {
        self.policy.release_bulk();
    }
}

#[derive(Debug)]
pub struct Admitted {
    pub response: reqwest::Response,
    pub hold: Hold,
}

#[derive(Default)]
pub struct Hold {
    export: Option<BulkHold>,
    place: Option<Slot>,
}

impl Hold {
    pub(crate) fn is_export(&self) -> bool {
        self.export.is_some()
    }
}

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hold")
            .field("export", &self.export.is_some())
            .field("place", &self.place.is_some())
            .finish()
    }
}

#[derive(Default)]
struct Accounting {
    epochs: HashMap<String, u64>,
}

/// The shared admission state of one Lichess client. One per process; every client shares its cooldown and lanes.
pub struct Policy {
    host: Arc<dyn Host>,
    meter: Arc<dyn Meter>,
    http: crate::net::Http,
    lifetime: CancellationToken,
    timeout: Duration,
    lanes: Mutex<Lanes>,
    /// When (by `now`, in milliseconds) a 429 answered to a background request (a sync, an
    /// export) ends: background requests wait until then.
    cooldown_until: Mutex<Option<i64>>,
    /// When a 429 answered to an interactive request ends: every request waits until then.
    interactive_cooldown_until: Mutex<Option<i64>>,
    /// The position lookups' policy: a request during a cooldown is refused instead of waiting
    /// it out (a saved answer is shown), they run side by side, and they are not metered.
    lookups: bool,
    now: Clock,
    accounting: Mutex<Accounting>,
    wanted_scopes: super::oauth::scopes::WantedScopes,
}

/// A clock in milliseconds.
pub(crate) type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// Milliseconds on Tokio's clock since the clock was made: each policy's own, so a paused test
/// clock moves it and nothing else does. A process-wide start, taken on the first runtime that
/// asked, once let the real time between two tests' runtimes into the second one's cooldowns.
fn monotonic_clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || millis(start.elapsed()))
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

use crate::tasks::lock;

/// A request Lichess did not answer within its deadline.
pub(crate) fn timed_out() -> CoreError {
    CoreError::new("Lichess didn't answer in time.").with_kind(ErrorKind::TimedOut)
}

use crate::tasks::aborted;

/// The cooldown a 429 starts: `Retry-After` in seconds, at most 5 minutes; 60 seconds when the
/// header is missing or not a number, and at least a second when it says 0.
pub(crate) fn cooldown_for(headers: &HeaderMap) -> Duration {
    crate::net::retry_after(headers).map_or(DEFAULT_COOLDOWN, |wait| {
        wait.clamp(MIN_COOLDOWN, MAX_COOLDOWN)
    })
}

impl Policy {
    /// A failure for the log: what a person is told is worded elsewhere.
    pub(crate) fn log_warning(&self, message: &str) {
        self.host.log(Level::Warn, "lichess", message);
    }

    /// `host` receives the warnings and `meter` the traffic; `lifetime` ends the accounting when
    /// the core closes.
    pub fn new(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: impl Into<crate::net::Http>,
        lifetime: CancellationToken,
    ) -> Arc<Policy> {
        Policy::with_timeout(host, meter, http, lifetime, REQUEST_TIMEOUT)
    }

    /// As `new`, with another request deadline (tests use a short one).
    pub fn with_timeout(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: impl Into<crate::net::Http>,
        lifetime: CancellationToken,
        timeout: Duration,
    ) -> Arc<Policy> {
        Policy::build(
            host,
            meter,
            http.into(),
            lifetime,
            timeout,
            false,
            (ORDINARY_AT_ONCE, ACTIONS_BESIDE),
        )
    }

    pub(crate) fn for_pictures(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: crate::net::Http,
        lifetime: CancellationToken,
    ) -> Arc<Policy> {
        Policy::build(
            host,
            meter,
            http,
            lifetime,
            REQUEST_TIMEOUT,
            false,
            (MAX_PICTURES, 0),
        )
    }

    /// The policy of one lookup origin (the explorer, the tablebase): a request during a
    /// cooldown fails at once with how long is left. Its cooldowns are timed on its own Tokio
    /// clock, as every policy's are, never the wall clock that stamps the saved lookups: a
    /// computer's clock set back once kept an origin refused for as long as it went back, and a
    /// paused test clock never ended a cooldown.
    pub(crate) fn for_lookups(
        host: Arc<dyn Host>,
        http: impl Into<crate::net::Http>,
        lifetime: CancellationToken,
        timeout: Duration,
    ) -> Arc<Policy> {
        // A lookup counts no traffic (`record`).
        Policy::build(
            host,
            Arc::new(Unmetered),
            http.into(),
            lifetime,
            timeout,
            true,
            (LOOKUPS_AT_ONCE, 0),
        )
    }

    fn build(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: crate::net::Http,
        lifetime: CancellationToken,
        timeout: Duration,
        lookups: bool,
        (max_ordinary, max_actions): (usize, usize),
    ) -> Arc<Policy> {
        Arc::new(Policy {
            host,
            meter,
            http,
            lifetime,
            timeout,
            lanes: Mutex::new(Lanes {
                max_ordinary,
                max_actions,
                ..Lanes::default()
            }),
            cooldown_until: Mutex::new(None),
            interactive_cooldown_until: Mutex::new(None),
            lookups,
            now: monotonic_clock(),
            accounting: Mutex::new(Accounting::default()),
            wanted_scopes: Default::default(),
        })
    }

    pub(crate) fn wanted_scopes(&self) -> &super::oauth::scopes::WantedScopes {
        &self.wanted_scopes
    }

    pub(crate) fn timeout(&self) -> Duration {
        self.timeout
    }

    pub(crate) fn http(&self) -> &crate::net::Http {
        &self.http
    }

    /// Ends with the core: requests are cancelled by it unless given another token.
    pub(crate) fn lifetime(&self) -> &CancellationToken {
        &self.lifetime
    }

    /// The epoch of `account` (lowercase). Usage started under an older epoch is dropped.
    pub(crate) fn epoch(&self, account: &str) -> u64 {
        lock(&self.accounting)
            .epochs
            .get(&account.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// The usage of work for `account` and `kind` starting now.
    pub fn usage(&self, account: &str, kind: UsageKind) -> Usage {
        let account = account.to_lowercase();
        Usage {
            epoch: self.epoch(&account),
            account,
            kind,
        }
    }

    fn record(&self, usage: &Usage, requests: u64, bytes: u64) {
        if self.lookups || self.lifetime.is_cancelled() || (requests == 0 && bytes == 0) {
            return;
        }
        if usage.epoch != self.epoch(&usage.account) {
            return;
        }
        self.meter
            .count(&usage.account, usage.kind, requests, bytes);
    }

    /// Traffic still arriving for these accounts is no longer counted.
    #[doc(hidden)]
    pub fn forget_usage(&self, accounts: &[String]) {
        let mut accounting = lock(&self.accounting);
        for name in accounts {
            *accounting.epochs.entry(name.to_lowercase()).or_insert(0) += 1;
        }
    }

    /// The body of a response, passed through with its bytes counted against `usage`.
    pub(crate) fn metered<S, B, E>(
        self: &Arc<Self>,
        body: S,
        usage: &Usage,
    ) -> impl Stream<Item = std::result::Result<B, E>>
    where
        S: Stream<Item = std::result::Result<B, E>>,
        B: AsRef<[u8]>,
    {
        let policy = Arc::clone(self);
        let usage = usage.clone();
        body.inspect_ok(move |chunk| policy.record(&usage, 0, chunk.as_ref().len() as u64))
    }

    /// Admit `request` in `lane` under the lanes, the cooldown and the deadline, and count it
    /// against `usage`. `cancel` ends the wait, the request and (for a stream) the body hand-off,
    /// with an abort.
    #[doc(hidden)]
    pub async fn send(
        self: &Arc<Self>,
        request: reqwest::Request,
        lane: Lane,
        usage: &Usage,
        cancel: &CancellationToken,
    ) -> Result<Admitted> {
        if cancel.is_cancelled() {
            return Err(aborted());
        }
        let hold = if lane == Lane::Export {
            Some(self.acquire_bulk(cancel).await?)
        } else {
            None
        };
        let (response, place) = match self.admitted(request, lane, cancel).await {
            Ok(admitted) => admitted,
            Err(cause) => {
                drop(hold);
                return Err(cause);
            }
        };
        self.record(usage, 1, 0);
        let place = place.filter(|_| lane.keeps_its_place_while_read());
        if !response.status().is_success() {
            // A failed export does not keep the lane.
            drop(hold);
            return Ok(Admitted {
                response,
                hold: Hold {
                    export: None,
                    place,
                },
            });
        }
        Ok(Admitted {
            response,
            hold: Hold {
                export: hold,
                place,
            },
        })
    }

    async fn admitted(
        self: &Arc<Self>,
        mut request: reqwest::Request,
        lane: Lane,
        cancel: &CancellationToken,
    ) -> Result<(reqwest::Response, Option<Slot>)> {
        let interactive = lane.interactive();
        if self.lookups
            && let Some(left) = self.cooldown_left(interactive)
        {
            return Err(rate_limited(left));
        }
        let url = request.url().to_string();
        let slot = if lane.takes_a_place() {
            Some(self.admit(interactive, cancel).await?)
        } else {
            self.cooled_down(interactive, cancel).await?;
            None
        };
        if lane == Lane::Live {
            request.headers_mut().insert(
                reqwest::header::ACCEPT_ENCODING,
                reqwest::header::HeaderValue::from_static("identity"),
            );
        }
        // The deadline covers the headers; `read_body` extends it to the body of a non-stream.
        // A provider's request is answered when it ends, however long that is.
        let deadline = if lane == Lane::Provide {
            Duration::MAX
        } else {
            self.timeout
        };
        let response = self.answered(request, lane, deadline, cancel).await?;
        if response.status().as_u16() == 429 {
            let cooldown = cooldown_for(response.headers());
            let until = if interactive {
                &self.interactive_cooldown_until
            } else {
                &self.cooldown_until
            };
            *lock(until) = Some((self.now)().saturating_add(millis(cooldown)));
            if self.lookups {
                return Err(rate_limited(cooldown));
            }
            let retry = crate::net::retry_after(response.headers())
                .map_or("none".to_string(), |wait| wait.as_secs_f64().to_string());
            let path: String = url_path(&url).chars().take(80).collect();
            self.host.log(
                Level::Warn,
                "request-policy",
                &format!(
                    "Lichess rate limited: {path} retryAfter={retry} cooldownMs={}",
                    cooldown.as_millis()
                ),
            );
        }
        Ok((response, slot))
    }

    async fn answered(
        &self,
        request: reqwest::Request,
        lane: Lane,
        deadline: Duration,
        cancel: &CancellationToken,
    ) -> Result<reqwest::Response> {
        let resendable = lane != Lane::Provide
            && matches!(
                *request.method(),
                reqwest::Method::GET | reqwest::Method::HEAD
            );
        let attempts = async {
            let mut request = request;
            let mut waits = RESENDS.iter();
            loop {
                let again = resendable.then(|| request.try_clone()).flatten();
                let cause = match self.http.execute(request).await {
                    Ok(response) => return Ok(response),
                    Err(cause) => cause,
                };
                let never_answered = cause.never_answered();
                self.host.log(
                    Level::Warn,
                    "request-policy",
                    &format!(
                        "Lichess request failed: {}",
                        with_sources(&cause.without_query())
                    ),
                );
                let wait = waits.next().filter(|_| never_answered);
                let (Some(wait), Some(again)) = (wait, again) else {
                    return Err(
                        CoreError::new("Could not reach Lichess").with_kind(ErrorKind::Offline)
                    );
                };
                tokio::time::sleep(*wait).await;
                request = again;
            }
        };
        tokio::select! {
            () = cancel.cancelled() => Err(aborted()),
            () = tokio::time::sleep(deadline) => Err(timed_out()),
            answer = attempts => answer,
        }
    }

    /// What is left of the cooldown a request of this kind waits out. A background request that
    /// Lichess rate-limited (a game sync during a blitz game) must not hold up the player's moves,
    /// which have limits of their own.
    fn cooldown_left(&self, interactive: bool) -> Option<Duration> {
        let mut until = *lock(&self.interactive_cooldown_until);
        if !interactive {
            until = until.max(*lock(&self.cooldown_until));
        }
        let left = until? - (self.now)();
        (left > 0).then(|| Duration::from_millis(left.unsigned_abs()))
    }

    /// A lane for a request, once its cooldown is over. The cooldown is waited out without a lane,
    /// so requests sleeping through it never keep the ones it does not apply to from running.
    async fn admit(
        self: &Arc<Self>,
        interactive: bool,
        cancel: &CancellationToken,
    ) -> Result<Slot> {
        let priority = if interactive { ACTION } else { 1 };
        loop {
            self.cooled_down(interactive, cancel).await?;
            let slot = self.acquire_slot(priority, cancel).await?;
            // A 429 that arrived while this waited for its lane starts another wait.
            if self.cooldown_left(interactive).is_none() {
                return Ok(slot);
            }
        }
    }

    async fn cooled_down(&self, interactive: bool, cancel: &CancellationToken) -> Result<()> {
        if let Some(left) = self.cooldown_left(interactive) {
            tokio::select! {
                () = tokio::time::sleep(left) => {}
                () = cancel.cancelled() => return Err(aborted()),
            }
        }
        Ok(())
    }

    async fn acquire_slot(
        self: &Arc<Self>,
        priority: u8,
        cancel: &CancellationToken,
    ) -> Result<Slot> {
        let (id, receive) = {
            let mut lanes = lock(&self.lanes);
            if cancel.is_cancelled() {
                return Err(aborted());
            }
            if lanes.waiting.len() >= MAX_WAITING {
                return Err(CoreError::new(
                    "Too many Lichess requests are pending. Retry shortly.",
                )
                .with_kind(ErrorKind::RateLimited));
            }
            lanes.next += 1;
            let id = lanes.next;
            let (start, receive) = oneshot::channel();
            lanes.waiting.push(Waiter {
                id,
                priority,
                start,
            });
            pump(&mut lanes);
            (id, receive)
        };
        // Owns the place in the queue or the started slot: a cancelled or dropped wait gives it back.
        let slot = Slot {
            policy: Arc::clone(self),
            id,
        };
        tokio::select! {
            biased;
            answer = receive => match answer {
                Ok(()) => Ok(slot),
                Err(_) => Err(aborted()),
            },
            _ = cancel.cancelled() => Err(aborted()),
        }
    }

    async fn acquire_bulk(self: &Arc<Self>, cancel: &CancellationToken) -> Result<BulkHold> {
        let (id, receive) = {
            let mut lanes = lock(&self.lanes);
            if cancel.is_cancelled() {
                return Err(aborted());
            }
            if !lanes.bulk_active {
                lanes.bulk_active = true;
                return Ok(self.hold());
            }
            lanes.next += 1;
            let id = lanes.next;
            let (start, receive) = oneshot::channel();
            lanes.bulk_waiting.push_back((id, start));
            (id, receive)
        };
        // A cancelled or dropped wait leaves the queue, or passes on a lane already handed to it.
        let mut waiting = BulkWait {
            policy: self,
            id,
            armed: true,
        };
        let answer = tokio::select! {
            biased;
            answer = receive => answer,
            _ = cancel.cancelled() => return Err(aborted()),
        };
        waiting.armed = false;
        match answer {
            Ok(()) => Ok(self.hold()),
            Err(_) => Err(aborted()),
        }
    }

    fn hold(self: &Arc<Self>) -> BulkHold {
        BulkHold {
            policy: Arc::clone(self),
        }
    }

    /// Pass the export lane to the next export that is waiting, or free it.
    fn release_bulk(&self) {
        let mut lanes = lock(&self.lanes);
        while let Some((_, start)) = lanes.bulk_waiting.pop_front() {
            if start.send(()).is_ok() {
                return;
            }
        }
        lanes.bulk_active = false;
    }
}

/// A lookup refused while its origin's cooldown runs: the message says how long is left.
fn rate_limited(left: Duration) -> CoreError {
    let seconds = left.as_millis().div_ceil(1000).max(1);
    let unit = if seconds == 1 { "second" } else { "seconds" };
    CoreError::new(format!("Too many lookups. Try again in {seconds} {unit}."))
        .with_kind(ErrorKind::RateLimited)
}

/// `cause` followed by each error beneath it, as `a: b: c`.
fn with_sources(cause: &dyn std::error::Error) -> String {
    let mut text = cause.to_string();
    let mut source = cause.source();
    while let Some(next) = source {
        text.push_str(": ");
        text.push_str(&next.to_string());
        source = next.source();
    }
    text
}

/// The path of a URL, without its origin or query (for logs).
fn url_path(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(url, |at| &url[at + 3..]);
    let path_start = after_scheme.find('/').unwrap_or(after_scheme.len());
    let path = &after_scheme[path_start..];
    path.split(['?', '#']).next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    use crate::test_host::TestHost;

    struct Breaks {
        broken: std::sync::atomic::AtomicUsize,
        dead: std::sync::atomic::AtomicUsize,
        seen: Mutex<Vec<reqwest::Method>>,
    }

    impl crate::net::Transport for Breaks {
        fn execute(&self, request: reqwest::Request) -> crate::net::Answer {
            lock(&self.seen).push(request.method().clone());
            let broken = self
                .broken
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok();
            let dead = self
                .dead
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok();
            let url = request.url().clone();
            Box::pin(async move {
                if dead {
                    std::future::pending::<()>().await;
                }
                if broken {
                    return Err(crate::net::NetError::Transport {
                        timeout: false,
                        message: "connection reset by peer".into(),
                    });
                }
                crate::net::answer(url, 200, &[], futures_util::stream::empty())
            })
        }
    }

    async fn sent_over(broken: usize, method: reqwest::Method) -> (bool, Vec<reqwest::Method>) {
        sent_over_dead(0, broken, method).await
    }

    fn breaking(dead: usize, broken: usize) -> (Arc<Policy>, Arc<Breaks>) {
        let transport = Arc::new(Breaks {
            broken: broken.into(),
            dead: dead.into(),
            seen: Mutex::default(),
        });
        let http = crate::net::Http::build(
            kchess_host::http::client(),
            None,
            None,
            Some(Arc::clone(&transport) as Arc<dyn crate::net::Transport>),
        )
        .unwrap();
        let policy = Policy::new(
            Arc::new(TestHost::default()),
            Arc::new(Unmetered),
            http,
            CancellationToken::new(),
        );
        (policy, transport)
    }

    async fn sent_over_dead(
        dead: usize,
        broken: usize,
        method: reqwest::Method,
    ) -> (bool, Vec<reqwest::Method>) {
        let (policy, transport) = breaking(dead, broken);
        let request = policy
            .http()
            .request(method, "http://lichess.test/api/account")
            .build()
            .unwrap();
        let usage = policy.usage("alice", UsageKind::Other);
        let answered = policy
            .send(request, Lane::Background, &usage, &CancellationToken::new())
            .await
            .is_ok();
        let seen = lock(&transport.seen).clone();
        (answered, seen)
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_is_sent_again_when_its_connection_breaks() {
        assert_eq!(
            sent_over(2, reqwest::Method::GET).await,
            (true, vec![reqwest::Method::GET; 3])
        );
        assert_eq!(
            sent_over(3, reqwest::Method::GET).await,
            (false, vec![reqwest::Method::GET; 3])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_lichess_is_slow_to_answer_is_never_sent_beside_itself() {
        let begun = Instant::now();
        assert_eq!(
            sent_over_dead(1, 0, reqwest::Method::GET).await,
            (false, vec![reqwest::Method::GET])
        );
        assert_eq!(begun.elapsed(), REQUEST_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_lichess_has_not_answered_yet_holds_up_nothing() {
        let (policy, transport) = breaking(1, 0);
        let usage = policy.usage("alice", UsageKind::Other);
        let ends = CancellationToken::new();
        let stream = policy
            .http()
            .get("http://lichess.test/api/stream/event")
            .build()
            .unwrap();
        let streaming = tokio::spawn({
            let policy = Arc::clone(&policy);
            let usage = usage.clone();
            let ends = ends.clone();
            async move { policy.send(stream, Lane::Live, &usage, &ends).await.is_ok() }
        });
        while lock(&transport.seen).is_empty() {
            tokio::task::yield_now().await;
        }
        let read = policy
            .http()
            .get("http://lichess.test/api/account")
            .build()
            .unwrap();
        let begun = Instant::now();
        assert!(
            policy
                .send(read, Lane::Background, &usage, &CancellationToken::new())
                .await
                .is_ok()
        );
        assert_eq!(begun.elapsed(), Duration::ZERO);
        ends.cancel();
        assert!(!streaming.await.unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_that_changes_something_is_sent_once() {
        assert_eq!(
            sent_over(1, reqwest::Method::POST).await,
            (false, vec![reqwest::Method::POST])
        );
    }

    struct Drips {
        every: Duration,
    }

    impl crate::net::Transport for Drips {
        fn execute(&self, request: reqwest::Request) -> crate::net::Answer {
            let every = self.every;
            let url = request.url().clone();
            let chunks = futures_util::stream::unfold(0, move |sent| async move {
                (sent < 3).then_some(())?;
                tokio::time::sleep(every).await;
                Some((
                    Ok::<_, std::io::Error>(format!("{sent}").into_bytes().into()),
                    sent + 1,
                ))
            });
            Box::pin(async move { crate::net::answer(url, 200, &[], chunks) })
        }
    }

    async fn read_drip(every: Duration) -> Result<String> {
        let http = crate::net::Http::build(
            kchess_host::http::client(),
            None,
            None,
            Some(Arc::new(Drips { every }) as Arc<dyn crate::net::Transport>),
        )
        .unwrap();
        let policy = Policy::new(
            Arc::new(TestHost::default()),
            Arc::new(Unmetered),
            http,
            CancellationToken::new(),
        );
        let client =
            crate::lichess::client::LichessClient::with_base("http://lichess.test", policy);
        let auth = client.anonymous(UsageKind::Other);
        client.get("/api/games", &auth).read_text(None).await
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_still_arriving_is_read_past_the_deadline() {
        assert_eq!(read_drip(REQUEST_TIMEOUT / 2).await.unwrap(), "012");
        let silent = read_drip(REQUEST_TIMEOUT + Duration::from_secs(1))
            .await
            .unwrap_err();
        assert_eq!(silent.kind, Some(ErrorKind::TimedOut));
    }

    /// Lichess takes players' logins in the query of `start-clocks`: a failed request is
    /// logged without it.
    #[tokio::test]
    async fn a_failed_request_is_logged_without_its_query() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map(|address| address.port())
            .expect("a free port");
        let mut cause = kchess_host::http::client()
            .build()
            .unwrap()
            .post(format!(
                "http://127.0.0.1:{port}/api/challenge/g/start-clocks?token1=lip_secret"
            ))
            .send()
            .await
            .expect_err("nothing listens there");
        if let Some(url) = cause.url_mut() {
            url.set_query(None);
        }
        let text = with_sources(&cause);
        assert!(!text.contains("lip_secret"), "{text}");
        assert!(text.contains("/start-clocks"), "{text}");
    }

    /// A cooldown lasts its time on a runtime that starts after another one's clock moved on.
    /// The clock's start was once one for the whole process, taken by the first runtime to read
    /// it: a later runtime's paused clock, started a moment later in real time, read as before
    /// that start until it caught up, and a minute's cooldown there lasted as long as the first
    /// runtime's clock had moved, less the real time between them, which load lengthens: seed 41
    /// of kchess-core's `random_correspondence_challenges_are_played_out` ran otherwise after
    /// the seeds before it than alone, and failed on a loaded machine.
    #[test]
    fn a_cooldown_on_a_later_runtime_lasts_its_time() {
        let cooldown = Duration::from_secs(60);
        let run = |ahead: Duration| -> Duration {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(true)
                .build()
                .unwrap();
            runtime.block_on(async {
                tokio::time::advance(ahead).await;
                let policy = quiet_policy();
                let cancel = CancellationToken::new();
                *lock(&policy.cooldown_until) = Some((policy.now)() + millis(cooldown));
                let started = Instant::now();
                drop(policy.admit(false, &cancel).await.expect("a slot"));
                started.elapsed()
            })
        };
        // The first runtime's clock is an hour on when its policy first reads it.
        let first = run(Duration::from_secs(3600));
        let later = run(Duration::ZERO);
        for waited in [first, later] {
            assert!(
                waited >= cooldown && waited < cooldown + Duration::from_secs(1),
                "waited {waited:?}"
            );
        }
    }

    fn quiet_policy() -> Arc<Policy> {
        Policy::new(
            TestHost::quiet(),
            Arc::new(Unmetered),
            kchess_host::http::client().build().unwrap(),
            CancellationToken::new(),
        )
    }

    /// Polls `future` once, so it queues, without waiting for it.
    async fn queue<F: std::future::Future + Unpin>(future: &mut F) {
        tokio::select! {
            biased;
            _ = future => panic!("admitted at once"),
            () = std::future::ready(()) => {}
        }
    }

    /// A request dropped after its slot was granted but before it ran again (a client that went
    /// away, its call aborted) gives the slot back instead of keeping it forever.
    #[tokio::test]
    async fn a_dropped_wait_returns_a_slot_granted_to_it() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let first = policy.acquire_slot(1, &cancel).await.expect("first slot");
        let second = policy
            .acquire_slot(ACTION, &cancel)
            .await
            .expect("second slot");
        let mut third = Box::pin(policy.acquire_slot(1, &cancel));
        queue(&mut third).await;
        drop(first);
        assert_eq!(lock(&policy.lanes).running.len(), 2, "granted to the third");
        drop(third);
        drop(second);
        let lanes = lock(&policy.lanes);
        assert_eq!(lanes.active, 0);
        assert!(lanes.running.is_empty() && lanes.waiting.is_empty());
    }

    #[tokio::test]
    async fn a_released_export_lets_the_policy_go() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let hold = policy.acquire_bulk(&cancel).await.expect("the lane");
        assert_eq!(Arc::strong_count(&policy), 2, "the hold keeps the policy");
        drop(hold);
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&policy), 1, "nothing else keeps it");
        assert!(!lock(&policy.lanes).bulk_active, "the lane is free");
    }

    #[tokio::test]
    async fn lichess_is_asked_one_thing_at_a_time_and_an_action_goes_beside_it() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let reading = policy.acquire_slot(1, &cancel).await.expect("a slot");
        let mut next_read = Box::pin(policy.acquire_slot(1, &cancel));
        queue(&mut next_read).await;
        let moving = policy
            .acquire_slot(ACTION, &cancel)
            .await
            .expect("a move goes beside the read");
        let mut next_move = Box::pin(policy.acquire_slot(ACTION, &cancel));
        queue(&mut next_move).await;
        drop(moving);
        next_move.await.expect("the next move");
        drop(reading);
        next_read.await.expect("the next read");
    }
}
