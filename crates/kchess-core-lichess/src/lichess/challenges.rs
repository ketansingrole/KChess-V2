//! Incoming and outgoing challenges: the reader of a
//! challenge event from an account's event stream, and the inbox of pending challenges that
//! emits `challenges:update` whenever it changes.
//!
//! The reader's rules: unknown keys pass, an optional key
//! may be absent but not null, lengths count UTF-16 units, and a malformed event is not a
//! challenge at all. The variant mapping comes from `kchess_domain`.

use kchess_contracts::CoreEvent;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::lichess::decode::{Loose, Object, object};

use crate::host::Host;
use kchess_contracts::error::{CoreError, Result as CoreResult};
pub use kchess_domain::records::challenge::{
    ChallengeEvent, ChallengeInfo, PlayerRef, TimeControl, read_challenge_event,
};

/// A real-time challenge Lichess stops reporting is forgotten after this long.
const LIVE_TTL_MS: i64 = 30 * 60_000;
/// A correspondence challenge, after this long.
const CORRESPONDENCE_TTL_MS: i64 = 14 * 86_400_000;
/// The inbox keeps this many; the oldest sighting goes first.
pub(crate) const MAX_CHALLENGES: usize = 50;

/// A Lichess game id: `^[a-zA-Z0-9]{8,12}$`.
pub(crate) fn is_game_id(text: &str) -> bool {
    (8..=12).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Pending challenges of every connected account, fed by whichever event stream is open. Every
/// change is reported as `challenges:update` with the whole list, newest first.
pub struct ChallengeInbox {
    entries: Mutex<Vec<ChallengeInfo>>,
    /// Challenges opened by their link. Lichess's listing leaves them out, so a listing keeps
    /// them until they are answered, withdrawn or expire. Locked after `entries`, never before.
    shown: Mutex<Vec<String>>,
    /// For each account whose listing is under way (lowercase), the challenges changed since it
    /// was asked for: the event stream's word, or an answer given here, is newer than the
    /// listing's. Locked after `entries`, never before.
    heard: Mutex<HashMap<String, Vec<String>>>,
    host: Arc<dyn Host>,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

use crate::tasks::lock;

impl ChallengeInbox {
    /// `now` is the clock; tests pass their own.
    pub(crate) fn new(
        host: Arc<dyn Host>,
        now: Arc<dyn Fn() -> i64 + Send + Sync>,
    ) -> ChallengeInbox {
        ChallengeInbox {
            entries: Mutex::new(Vec::new()),
            shown: Mutex::new(Vec::new()),
            heard: Mutex::new(HashMap::new()),
            host,
            now,
        }
    }

    /// The pending challenges, newest first.
    pub fn list(&self) -> Vec<ChallengeInfo> {
        let mut entries = lock(&self.entries);
        self.prune(&mut entries);
        sorted(&entries)
    }

    pub fn get(&self, id: &str) -> Option<ChallengeInfo> {
        let mut entries = lock(&self.entries);
        self.prune(&mut entries);
        entries.iter().find(|info| info.id == id).cloned()
    }

    /// Apply one event-stream event; returns the challenge when it is new and incoming.
    pub(crate) fn ingest(&self, account: &str, raw: &Value) -> Option<ChallengeInfo> {
        let now = (self.now)();
        let event = read_challenge_event(account, raw, now)?;
        let mut entries = lock(&self.entries);
        let position = entries.iter().position(|info| info.id == event.info.id);
        let fresh = if event.kind == "challenge" {
            // Lichess repeats pending challenges whenever the stream reconnects; keep the first
            // sighting (its place and its time).
            let known_time = position.map(|at| entries[at].received_at);
            let mut info = event.info.clone();
            match position {
                Some(at) => {
                    if let Some(time) = known_time {
                        info.received_at = time;
                    }
                    entries[at] = info;
                }
                None => entries.push(info),
            }
            while entries.len() > MAX_CHALLENGES {
                entries.remove(0);
            }
            known_time.is_none()
                && event.info.direction == kchess_contracts::types::ChallengeDirection::In
        } else {
            entries.retain(|info| info.id != event.info.id);
            lock(&self.shown).retain(|id| *id != event.info.id);
            false
        };
        self.heard(&event.info.id);
        self.emit(&entries);
        fresh.then_some(event.info)
    }

    /// Replace `account`'s challenges with the pending ones Lichess lists for it
    /// (`GET /api/challenge`, `{ in, out }`), for an account whose event stream is not open. A
    /// challenge already known keeps its first sighting; one no longer listed was answered or
    /// withdrawn elsewhere. Returns the incoming ones not seen before, or None when the listing is
    /// malformed (the inbox is left as it was).
    pub(crate) fn sync(&self, account: &str, listed: &Value) -> Option<Vec<ChallengeInfo>> {
        let now = (self.now)();
        let listed: Listing = object(listed)?;
        let mut read = Vec::new();
        for item in listed.incoming.iter().chain(&listed.outgoing) {
            // One malformed challenge is skipped, as the stream skips a malformed event.
            if let Some(event) = read_challenge_event(account, &as_event(item), now) {
                read.push(event.info);
            }
        }
        let mut entries = lock(&self.entries);
        // What the stream said, or an answer given here, after the listing was asked for stands:
        // a challenge received meanwhile is not dropped, nor one withdrawn or answered brought back.
        let heard = lock(&self.heard)
            .get(&account.to_lowercase())
            .cloned()
            .unwrap_or_default();
        read.retain(|info| !heard.contains(&info.id));
        let listed_ids: Vec<String> = read.iter().map(|info| info.id.clone()).collect();
        let before = entries.clone();
        let mut fresh = Vec::new();
        for mut info in read {
            match entries.iter().position(|known| known.id == info.id) {
                Some(at) => {
                    info.received_at = entries[at].received_at;
                    entries[at] = info;
                }
                None => {
                    if info.direction == kchess_contracts::types::ChallengeDirection::In {
                        fresh.push(info.clone());
                    }
                    entries.push(info);
                }
            }
        }
        let mut shown = lock(&self.shown);
        entries.retain(|info| {
            !info.account.eq_ignore_ascii_case(account)
                || listed_ids.contains(&info.id)
                || shown.contains(&info.id)
                || heard.contains(&info.id)
        });
        shown.retain(|id| entries.iter().any(|info| info.id == *id));
        drop(shown);
        while entries.len() > MAX_CHALLENGES {
            entries.remove(0);
        }
        if *entries != before {
            self.emit(&entries);
        }
        Some(fresh)
    }

    /// A challenge `account` read by its link (`GET /api/challenge/{id}/show`). One still open
    /// joins the inbox, where it is accepted, declined or withdrawn as any other; one already
    /// answered, or sent to another player, is refused with what happened to it.
    pub fn shown(&self, account: &str, raw: &Value) -> CoreResult<ChallengeInfo> {
        let shown: ShownChallenge = object(raw).unwrap_or_default();
        let gone = match shown.status.0.as_deref().unwrap_or("") {
            "created" | "offline" => None,
            "accepted" => Some("That challenge was already accepted."),
            "declined" => Some("That challenge was declined."),
            "canceled" => Some("That challenge was withdrawn."),
            _ => Some("That challenge is no longer open."),
        };
        if let Some(message) = gone {
            return Err(CoreError::new(message));
        }
        let ours = |user: &Option<Object<UserId>>| {
            user.as_ref()
                .and_then(|user| user.0.as_ref())
                .and_then(|user| user.id.0.as_deref())
                .is_some_and(|id| id.eq_ignore_ascii_case(account))
        };
        // Sent to someone else: only they can answer it. An open one (no one named) is anyone's.
        let named = shown.dest_user.is_some();
        if named && !ours(&shown.dest_user) && !ours(&shown.challenger) {
            return Err(CoreError::new(format!(
                "That challenge is for another player, not @{account}."
            )));
        }
        let event = as_event(raw);
        let Some(read) = read_challenge_event(account, &event, (self.now)()) else {
            return Err(CoreError::new(
                "Lichess sent a challenge KChess cannot read.",
            ));
        };
        // Marked before it joins: a listing read before the show and applied after it would
        // otherwise drop it, and Accept found it no longer open.
        {
            let mut shown = lock(&self.shown);
            if !shown.contains(&read.info.id) {
                shown.push(read.info.id.clone());
            }
        }
        self.ingest(account, &event);
        Ok(self.get(&read.info.id).unwrap_or(read.info))
    }

    /// Remove one challenge that was answered here (accepted, declined or withdrawn).
    pub fn remove(&self, id: &str) {
        let mut entries = lock(&self.entries);
        let before = entries.len();
        entries.retain(|info| info.id != id);
        lock(&self.shown).retain(|shown| shown != id);
        self.heard(id);
        if entries.len() != before {
            self.emit(&entries);
        }
    }

    /// `account`'s listing was asked for: from now until `listing_ended`, the challenges the
    /// stream changes or that are answered here keep that state when the listing applies.
    pub(crate) fn listing_started(&self, account: &str) {
        lock(&self.heard).insert(account.to_lowercase(), Vec::new());
    }

    /// `account`'s listing applied, failed or was cancelled.
    pub(crate) fn listing_ended(&self, account: &str) {
        lock(&self.heard).remove(&account.to_lowercase());
    }

    /// `id` changed now: newer than every listing under way. Ids are Lichess's, unique across
    /// accounts, so each listing records it.
    fn heard(&self, id: &str) {
        for ids in lock(&self.heard).values_mut() {
            if !ids.iter().any(|known| known == id) {
                ids.push(id.to_string());
            }
        }
    }

    /// Forget an account's challenges (it was disconnected).
    pub fn forget(&self, account: &str) {
        let mut entries = lock(&self.entries);
        let before = entries.len();
        entries.retain(|info| !info.account.eq_ignore_ascii_case(account));
        lock(&self.shown).retain(|id| entries.iter().any(|info| info.id == *id));
        if entries.len() != before {
            self.emit(&entries);
        }
    }

    fn prune(&self, entries: &mut Vec<ChallengeInfo>) {
        let now = (self.now)();
        entries.retain(|info| {
            let ttl = match info.time_control {
                TimeControl::Clock { .. } => LIVE_TTL_MS,
                _ => CORRESPONDENCE_TTL_MS,
            };
            now - info.received_at <= ttl
        });
    }

    /// `changed(list())`: the whole list as `challenges:update` carries it.
    fn emit(&self, entries: &[ChallengeInfo]) {
        self.host.emit(CoreEvent::ChallengesUpdate(sorted(entries)));
    }
}

/// `GET /api/challenge`: the pending challenges, `{ in, out }`. Each is kept as Lichess sent it
/// for `read_challenge_event`, which reads a challenge wherever one arrives.
#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "in")]
    incoming: Vec<Value>,
    #[serde(rename = "out")]
    outgoing: Vec<Value>,
}

/// What `GET /api/challenge/{id}/show` says of whether a challenge can still be answered here.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ShownChallenge {
    status: Loose<String>,
    /// Absent or null for an open challenge, which anyone may accept.
    dest_user: Option<Object<UserId>>,
    challenger: Option<Object<UserId>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UserId {
    id: Loose<String>,
}

/// The speed of a challenge as Lichess lists or shows it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct ChallengeSpeed {
    speed: Loose<String>,
}

/// A challenge listed or shown, as the event stream would send it. Neither answer has `compat`;
/// Lichess keeps bullet off the Board API.
fn as_event(challenge: &Value) -> Value {
    let speed: ChallengeSpeed = object(challenge).unwrap_or_default();
    let board = !matches!(
        speed.speed.0.as_deref().unwrap_or(""),
        "bullet" | "ultraBullet"
    );
    json!({ "type": "challenge", "challenge": challenge, "compat": { "board": board } })
}

/// Newest first; a stable sort keeps the insertion order of equal times.
fn sorted(entries: &[ChallengeInfo]) -> Vec<ChallengeInfo> {
    let mut list = entries.to_vec();
    list.sort_by_key(|a| std::cmp::Reverse(a.received_at));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_host::TestHost;
    use std::sync::atomic::{AtomicI64, Ordering};

    fn challenge(overrides: Value) -> Value {
        let mut challenge = json!({
            "id": "AbCd1234",
            "status": "created",
            "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
            "destUser": { "id": "alice", "name": "Alice", "rating": 1650 },
            "variant": { "key": "standard", "name": "Standard" },
            "rated": true,
            "speed": "rapid",
            "timeControl": { "type": "clock", "limit": 600, "increment": 5 },
            "color": "white",
        });
        for (key, value) in overrides.as_object().cloned().unwrap_or_default() {
            challenge[key] = value;
        }
        json!({ "type": "challenge", "challenge": challenge, "compat": { "board": true } })
    }

    #[test]
    fn announces_a_challenge_once_removes_it_when_cancelled_and_forgets_stale_ones() {
        let clock = Arc::new(AtomicI64::new(1_000));
        let now = Arc::clone(&clock);
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(
            Arc::clone(&host) as Arc<dyn Host>,
            Arc::new(move || now.load(Ordering::SeqCst)),
        );
        assert_eq!(
            inbox
                .ingest("Alice", &challenge(json!({})))
                .map(|info| info.id),
            Some("AbCd1234".to_string())
        );
        // Lichess repeats pending challenges after a reconnect: not new again.
        assert!(inbox.ingest("Alice", &challenge(json!({}))).is_none());
        assert_eq!(inbox.list().len(), 1);
        let cancelled = json!({
            "type": "challengeCanceled",
            "challenge": challenge(json!({}))["challenge"].clone(),
        });
        inbox.ingest("Alice", &cancelled);
        assert!(inbox.list().is_empty());
        inbox.ingest("Alice", &challenge(json!({})));
        clock.fetch_add(29 * 60_000, Ordering::SeqCst);
        assert_eq!(
            inbox.list().len(),
            1,
            "a live challenge is kept for half an hour"
        );
        clock.fetch_add(2 * 60_000, Ordering::SeqCst);
        assert!(inbox.list().is_empty());
        inbox.ingest(
            "Alice",
            &challenge(json!({ "timeControl": { "type": "correspondence", "daysPerTurn": 3 } })),
        );
        clock.fetch_add(3 * 86_400_000, Ordering::SeqCst);
        assert_eq!(inbox.list().len(), 1);
        inbox.forget("alice");
        assert!(inbox.list().is_empty());
        assert!(!host.named("challenges:update").is_empty());
    }

    /// A challenge opened by its link joins the inbox while it is open to the account; one
    /// answered already, or sent to someone else, is refused and left out.
    #[test]
    fn a_shown_challenge_joins_the_inbox_only_while_it_is_open_to_the_account() {
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(Arc::clone(&host) as Arc<dyn Host>, Arc::new(|| 1_000));
        let shown = |overrides: Value| challenge(overrides)["challenge"].clone();
        let info = inbox.shown("Alice", &shown(json!({}))).unwrap();
        assert_eq!(
            info.direction,
            kchess_contracts::types::ChallengeDirection::In
        );
        assert_eq!(inbox.list().len(), 1);
        // An open challenge names nobody: anyone may take it.
        let open = shown(json!({ "id": "Open1234", "challenger": null, "destUser": null }));
        assert_eq!(inbox.shown("Carol", &open).unwrap().opponent.name, "Anyone");
        assert_eq!(inbox.list().len(), 2);
        let refused = [
            (
                json!({ "id": "Took1234", "status": "accepted" }),
                "That challenge was already accepted.",
            ),
            (
                json!({ "id": "Gone1234", "status": "canceled" }),
                "That challenge was withdrawn.",
            ),
            (
                json!({ "id": "NoNo1234", "status": "declined" }),
                "That challenge was declined.",
            ),
        ];
        for (overrides, message) in refused {
            assert_eq!(
                inbox.shown("Alice", &shown(overrides)).unwrap_err().message,
                message
            );
        }
        assert_eq!(
            inbox
                .shown("Carol", &shown(json!({ "id": "Else1234" })))
                .unwrap_err()
                .message,
            "That challenge is for another player, not @Carol."
        );
        assert_eq!(inbox.list().len(), 2);
    }

    #[test]
    fn a_listing_replaces_only_its_own_accounts_challenges_and_a_malformed_one_changes_nothing() {
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(Arc::clone(&host) as Arc<dyn Host>, Arc::new(|| 1_000));
        inbox.ingest("Alice", &challenge(json!({})));
        let to_bob = challenge(json!({
            "id": "BobChal1",
            "destUser": { "id": "bob", "name": "Bob" },
            "direction": "in",
        }))["challenge"]
            .clone();
        let fresh = inbox
            .sync("Bob", &json!({ "in": [to_bob], "out": [] }))
            .unwrap();
        assert_eq!(fresh.len(), 1);
        assert_eq!(inbox.list().len(), 2);
        assert!(inbox.sync("Bob", &json!({ "in": "nope" })).is_none());
        assert_eq!(inbox.list().len(), 2);
        assert!(
            inbox
                .sync("Bob", &json!({ "in": [], "out": [] }))
                .unwrap()
                .is_empty()
        );
        let left = inbox.list();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].account, "Alice");
    }

    /// Lichess's listing leaves out a challenge opened by its link: one read before the link was
    /// shown and applied after it dropped the challenge, and Accept answered "That challenge is no
    /// longer open" without asking Lichess (Windows CI, 2026-12-02). It stays until it is answered.
    #[test]
    fn a_challenge_opened_by_its_link_outlives_a_listing_without_it() {
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(Arc::clone(&host) as Arc<dyn Host>, Arc::new(|| 1_000));
        let raw = challenge(json!({ "id": "Link1234" }))["challenge"].clone();
        inbox.shown("Alice", &raw).unwrap();
        inbox
            .sync("Alice", &json!({ "in": [], "out": [] }))
            .unwrap();
        assert!(inbox.get("Link1234").is_some(), "the listing dropped it");
        inbox.remove("Link1234");
        // Answered, it is an ordinary challenge again: shown and listed elsewhere later, a
        // listing without it removes it.
        inbox.ingest("Alice", &challenge(json!({ "id": "Link1234" })));
        inbox
            .sync("Alice", &json!({ "in": [], "out": [] }))
            .unwrap();
        assert!(inbox.get("Link1234").is_none());
    }

    /// A listing asked for before the stream brought a challenge, and applied after, removed it
    /// and the app with it (`e2e::background::an_earlier_inbox_read_does_not_hide_a_new_challenge`,
    /// Linux merge queue, 2026-12-02); one listing a challenge withdrawn or answered meanwhile
    /// brought it back. What changed after the listing was asked for stands.
    #[test]
    fn a_listing_keeps_what_changed_after_it_was_asked_for() {
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(Arc::clone(&host) as Arc<dyn Host>, Arc::new(|| 1_000));
        let raw = |id: &str| challenge(json!({ "id": id }))["challenge"].clone();
        inbox.ingest("Alice", &challenge(json!({ "id": "Gone1234" })));
        inbox.ingest("Alice", &challenge(json!({ "id": "Took1234" })));
        inbox.listing_started("Alice");
        // Lichess listed these two before the stream withdrew one and the player accepted the
        // other, and before the stream brought a new one.
        let listed = json!({ "in": [raw("Gone1234"), raw("Took1234")], "out": [] });
        inbox.ingest("Alice", &challenge(json!({ "id": "Late1234" })));
        inbox.ingest(
            "Alice",
            &json!({ "type": "challengeCanceled", "challenge": raw("Gone1234") }),
        );
        inbox.remove("Took1234");
        assert!(inbox.sync("Alice", &listed).unwrap().is_empty());
        inbox.listing_ended("Alice");
        let ids: Vec<String> = inbox.list().into_iter().map(|info| info.id).collect();
        assert_eq!(ids, ["Late1234"]);
        // The next listing is newer than all of it: one without the challenge removes it.
        inbox.listing_started("Alice");
        inbox
            .sync("Alice", &json!({ "in": [], "out": [] }))
            .unwrap();
        inbox.listing_ended("Alice");
        assert!(inbox.list().is_empty());
    }

    /// The listing and the show are read as records: a field missing or of another shape reads
    /// as it did when each was picked from the JSON.
    #[test]
    fn listed_and_shown_challenges_keep_their_fallbacks() {
        let raw = |overrides: Value| challenge(overrides)["challenge"].clone();
        let inbox = || ChallengeInbox::new(TestHost::new() as Arc<dyn Host>, Arc::new(|| 1_000));
        // `{ in, out }`: both lists, as lists, in an object; anything else changes nothing.
        for malformed in [
            json!({ "in": [] }),
            json!({ "out": [] }),
            json!({ "in": [], "out": null }),
            json!({ "in": {}, "out": [] }),
            json!([[], []]),
            json!(null),
        ] {
            assert!(inbox().sync("Alice", &malformed).is_none(), "{malformed}");
        }
        // Ins before outs; an entry that is not a challenge is skipped.
        let listed = inbox()
            .sync(
                "Alice",
                &json!({ "in": [raw(json!({})), 7], "out": [], "extra": true }),
            )
            .unwrap();
        assert_eq!(listed.len(), 1);
        // No speed, or one of another type, is not bullet: the board may play it.
        for speed in [json!(null), json!(3), json!("bullet"), json!("ultraBullet")] {
            let mut item = raw(json!({ "speed": speed.clone() }));
            if speed.is_null() {
                item.as_object_mut().unwrap().remove("speed");
            }
            let event = as_event(&item);
            let bullet = matches!(speed.as_str(), Some("bullet" | "ultraBullet"));
            assert_eq!(event["compat"]["board"], json!(!bullet), "{speed}");
            assert_eq!(event["challenge"], item);
        }
        let shown = |overrides: Value| inbox().shown("Alice", &raw(overrides));
        // A status missing, or not text, is no longer open.
        for status in [json!(null), json!(1), json!({ "status": "created" })] {
            assert_eq!(
                shown(json!({ "status": status })).unwrap_err().message,
                "That challenge is no longer open."
            );
        }
        let mut no_status = raw(json!({}));
        no_status.as_object_mut().unwrap().remove("status");
        assert_eq!(
            inbox().shown("Alice", &no_status).unwrap_err().message,
            "That challenge is no longer open."
        );
        assert!(inbox().shown("Alice", &json!([])).is_err());
        assert!(shown(json!({ "status": "offline" })).is_ok());
        // Named to someone, by an id of any case, or sent by the account: it is ours.
        assert!(shown(json!({ "destUser": { "id": "ALICE", "name": "Alice" } })).is_ok());
        let ours = json!({
            "destUser": { "id": "carol", "name": "Carol" },
            "challenger": { "id": "alice", "name": "Alice" },
        });
        assert!(shown(ours).is_ok());
        // Named to someone whose id is missing or not text, or as something not an object: not
        // ours. Null names nobody.
        let theirs = "That challenge is for another player, not @Alice.";
        for dest in [
            json!({}),
            json!({ "id": 7 }),
            json!("alice"),
            json!(["alice"]),
        ] {
            let overrides = json!({ "destUser": dest, "challenger": { "name": "Bob" } });
            assert_eq!(shown(overrides).unwrap_err().message, theirs, "{dest}");
        }
        let open = json!({ "id": "Open1234", "destUser": null, "challenger": null });
        assert!(shown(open).is_ok());
    }
}
