# 0328. The challenge inbox keeps a challenge's first sighting, and the newest word on it wins over a listing

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess repeats every pending challenge whenever an account's event stream reconnects. Its
listing (`GET /api/challenge`) leaves out a challenge opened by its link
(`GET /api/challenge/{id}/show`): a listing read before the link was shown and applied after it
dropped the challenge, and Accept then answered "That challenge is no longer open" without asking
Lichess (Windows CI, 2026-12-02). A listing asked for before the stream brought a challenge, and
applied after, removed it (`e2e::background::an_earlier_inbox_read_does_not_hide_a_new_challenge`,
Linux merge queue, 2026-12-02); one that listed a challenge withdrawn or answered meanwhile
brought it back. Neither the listing nor the show carries the stream's `compat`; Lichess keeps
bullet and ultraBullet off the Board API. A shown challenge with no `destUser` (absent or null)
is open, and anyone may accept it. Lichess stops reporting a challenge without always saying so.

## Decision
- `ChallengeInbox::ingest` keeps a challenge's first sighting: a repeated one keeps its place and
  its `received_at`, and is not reported as new.
- A listing or show is turned into a stream event by `as_event`, with `compat.board` false for
  bullet and ultraBullet, and read by the same `read_challenge_event`; a malformed listed
  challenge is skipped as the stream skips a malformed event, and a malformed listing leaves the
  inbox as it was.
- `ChallengeInbox::shown` marks the challenge in `shown` before it joins the inbox, and `sync`
  keeps a shown challenge until it is answered, withdrawn or expires.
- From `listing_started` to `listing_ended`, every challenge the stream changes or that is
  answered here is recorded in `heard` for every listing under way (Lichess ids are unique across
  accounts), and `sync` neither drops nor brings back a heard challenge.
- `shown` and `heard` are locked after `entries`, never before.
- A real-time challenge is forgotten 30 minutes after its first sighting, a correspondence one
  after 14 days (`LIVE_TTL_MS`, `CORRESPONDENCE_TTL_MS`); the inbox holds at most
  `MAX_CHALLENGES` (50), dropping the oldest sighting first. These are KChess's bounds, not
  figures Lichess publishes.
- The list is newest first by a stable sort, so equal times keep insertion order.

## Consequences
A change must keep the shown mark before `ingest`, the `heard` record on every change and answer,
and the lock order. The tests
`a_challenge_opened_by_its_link_outlives_a_listing_without_it` and
`a_listing_keeps_what_changed_after_it_was_asked_for` hold the two failures.

## Where
- `crates/kchess-core-lichess/src/lichess/challenges.rs`: `ChallengeInbox`, `ChallengeInbox::ingest`, `ChallengeInbox::sync`, `ChallengeInbox::shown`, `ChallengeInbox::heard`, `ChallengeInbox::prune`, `as_event`, `sorted`
