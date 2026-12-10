# 0156. The Lichess streams that carry keep-alives count as stalled after three missed ones

Status: Accepted, 2026-12-10.

## Context
A live stream whose connection dies silently (hotel Wi-Fi roaming, a phone changing networks)
sends nothing, and only its stall deadline notices. That deadline was 45 s for every stream, so a
live game sat on a dead connection for about 41 s (`docs/benchmarks/2026-12-10-slow-networks.md`),
long enough to lose a blitz game on time.

Facts about Lichess the code cannot show:

- The event stream and the board game stream send a keep-alive every 7 s from the stream actor
  itself (lila `modules/api/src/main/EventStream.scala` and
  `modules/bot/src/main/GameStateStream.scala`: `scheduleOnce(7.second, self, CheckOnline)`, then
  `queue.offer(None)`).
- The seek stream (`POST /api/board/seek`) sends one every 10 s, after the first 10 s
  (lila `modules/lobby/src/main/BoardApiHookStream.scala`: `scheduleWithFixedDelay(10.seconds,
  10.seconds)`, then `queue.offer(None)`).
- TV and watched games have none: they are silent while a player thinks.

## Decision
A stream Lichess keeps alive names how often (`StreamRequest::kept_alive`), and counts as stalled
after `stalled_after` that: three missed keep-alives and a second to spare. The event stream and
the board game stream (`EVENTS_KEEP_ALIVE`, 7 s) stall after 22 s, the seek stream
(`SEEK_KEEP_ALIVE`, 10 s) after 31 s. Every other stream keeps `IDLE`, 45 s.

## Consequences
A dead live game is noticed after about 18 s instead of 41 s. Should Lichess space its
keep-alives out, these streams would reconnect while healthy; the intervals have to follow it.

## Where
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `EVENTS_KEEP_ALIVE`, `SEEK_KEEP_ALIVE`, `stalled_after`
- `crates/kchess-core-lichess/src/lichess/online/requests.rs`: `StreamRequest::kept_alive`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`, `session/play.rs`, `session/start.rs`: the streams marked
