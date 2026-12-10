# 0409. Lichess requests are admitted through shared lanes, separate 429 cooldowns and a deadline, and only reads are sent again

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess rate-limits with 429 and a `Retry-After` header, sometimes missing, unreadable or `0`.
Its limits on game actions (moves, resign, abort, draw, takeback, claim, berserk) are separate
from those on everything else, so a 429 answered to a game sync during a blitz game says nothing
about the player's next move. A mutation that failed without an answer may still have happened,
so sending it again could repeat it. Some requests never answer within a deadline by design: a
live stream (events, games, seeks, TV), a long feed, a game export, and an external engine's long
poll for work or its streamed analysis, which Lichess answers only once the request or the search
ends. A compressor between Lichess and KChess buffers a live stream's lines until it has a block.
The opening explorer and tablebase answer each lookup in a moment, and a lookup has a saved
answer to show when it is refused. Lichess takes players' logins in the query of
`/api/challenge/{id}/start-clocks`.

## Decision
- `Policy` runs at most `MAX_ACTIVE` (2) requests at once; `pump` hands freed slots to the
  highest-priority waiter, interactive before the rest, first come first served among equals.
  At most `MAX_WAITING` requests queue; more are refused.
- A 429 starts a cooldown of `Retry-After` clamped between `MIN_COOLDOWN` (1 s) and
  `MAX_COOLDOWN` (5 min), `DEFAULT_COOLDOWN` (60 s) when absent (`cooldown_for`). A 429 to a
  `Lane::Interactive` request sets `interactive_cooldown_until`, which every request waits out;
  any other sets `cooldown_until`, which only non-interactive requests wait out
  (`Policy::cooldown_left`). The cooldown is slept through before taking a slot (`Policy::admit`),
  so waiting requests never keep others from running, and a 429 that arrived while one waited for
  its slot starts another wait. Nothing replays a request after a 429.
- A request has `REQUEST_TIMEOUT` (30 s) to send its headers. `Lane::Export`, `Lane::Feed`,
  `Lane::Live` and `Lane::Provide` bodies are read without it (`Lane::streamed`); `Lane::Provide`
  headers have no deadline either. `Lane::Live` asks for `Accept-Encoding: identity`.
- Game exports (`Lane::Export`) also hold a bulk lane of their own, one at a time, from admission
  until their body is read, cancelled or fails (`BulkHold`); a failed answer frees it at once. A
  ten-minute backstop (`BULK_HOLD`) frees a hold dropped unread, and is aborted when the hold
  ends so it never keeps the policy, and through it a closed core's host, HTTP client and usage
  database, alive.
- Only GET and HEAD are sent again (`Policy::answered`): after a connection that broke without
  an answer, after `RESENDS` (200 ms, then 1 s), and alongside a request still unanswered after
  `HEDGE_AFTER` (5 s), at most `EXTRA_SENDS` (2) extra sends. Mutations and `Lane::Provide` are
  sent once. A failed request is logged without its query (`with_sources` over
  `without_query`), and a 429 is logged with only its path (`url_path`).
- Slots and queue places are owned values (`Slot`, `BulkWait`) whose `Drop` gives them back, so
  a caller cancelled or dropped mid-admission, even after its slot was granted, never keeps one.
- Cooldowns are timed by each policy's own Tokio clock (`monotonic_clock`), started when the
  policy is built: never the wall clock, which a computer set back once kept a lookup origin
  refused as long as it went back, and never a start shared by the process, which let the real
  time between two test runtimes into the second one's cooldowns.
- Lookup origins (`Policy::for_lookups`) run up to `MAX_LOOKUPS` (16) side by side, are not
  metered, and fail at once during a cooldown with how long is left (`rate_limited`), so a saved
  answer is shown instead.
- The Lichess client and the external engine host each have their own `Policy`, so the engine's
  long-held requests never take Lichess's lanes.

## Consequences
A new request names its `Lane`; a game action must use `Lane::Interactive` or a rate limit on
it would hold up syncs, and a sync must not use it or its 429 would hold up moves. Retrying a
mutation would need a way to tell whether it happened. A new owned admission resource must give
itself back on drop. Cooldown tests pause and advance the Tokio clock.

## Where
- `crates/kchess-core-lichess/src/lichess/policy.rs`: `Policy`, `Lane`, `Policy::admit`, `Policy::answered`, `Policy::cooldown_left`, `Policy::for_lookups`, `cooldown_for`, `monotonic_clock`, `pump`, `Slot`, `BulkWait`, `BulkHold`
- `crates/kchess-core-lichess/src/lichess/services.rs`
