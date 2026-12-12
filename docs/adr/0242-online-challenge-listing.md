# 0242. Challenges are listed in the background, one listing per account, and a retried listing starts afresh

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess can take a request's whole deadline (30 s, `REQUEST_TIMEOUT`) to answer
`GET /api/challenge`. An account's open event stream keeps the inbox current by itself, but
challenges withdrawn or answered while it was down are only dropped by a listing. What the stream
says after a listing's request goes is newer than that listing. A challenge the stream replayed
as open, then withdrawn with its answer lost, stayed in the inbox for good when a retried listing
kept the first attempt's start.

## Decision
`list_challenges_later` lists in the background, so `ongoing` answers without waiting, and the
result reaches the app as `ChallengeReceived` and `ChallengesUpdate` events. One listing runs per
account (`listing_challenges`); asked again while one runs, that one answers. The listing marks
its start (`listing_started`) before the request goes, and again on each retry. While the
account's event stream is open, a transient failure is retried (`RETRY`); a failure leaves the
inbox as it was.

A stream that carries the account's challenges names the account's login (`Listen::challenges`, set
by `start_event_stream`); each time it opens, the inbox is brought up to date from Lichess's
listing (`list_challenges_later`), since a reconnect replays only the challenges still open, and
one withdrawn or answered while the stream was down stayed in the inbox (2026-12-03).

## Consequences
A change must keep `listing_started` before every request, and `listing_ended` on every way out.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::list_challenges_later`, `OnlineSession::sync_challenges`, `OnlineSession::has_event_stream`
- `crates/kchess-core-lichess/src/lichess/challenges.rs`: `ChallengeInbox::listing_started`,
  `ChallengeInbox::listing_ended`, `ChallengeInbox::sync`
- `crates/kchess-core-lichess/src/lichess/online/requests.rs`: `Listen`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `OnlineSession::start_event_stream`
