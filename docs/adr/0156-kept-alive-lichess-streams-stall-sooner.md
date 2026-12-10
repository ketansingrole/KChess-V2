# 0156. The Lichess streams that carry keep-alives count as stalled after 22 s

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
- The seek stream (`POST /api/board/seek`) shows no keep-alive in the code read, and TV and watched
  games have none: they are silent while a player thinks.

## Decision
The event stream and the board game stream are `kept_alive`: they count as stalled after
`KEPT_ALIVE_IDLE`, 22 s, three missed keep-alives and a second to spare. Every other stream keeps
`IDLE`, 45 s.

## Consequences
A dead live game is noticed after about 18 s instead of 41 s. Should Lichess space its
keep-alives out past about 7 s, these streams would reconnect while healthy; the stall deadline
has to follow it. The seek stream may join once it is known to carry keep-alives.

## Where
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `KEPT_ALIVE_IDLE`
- `crates/kchess-core-lichess/src/lichess/online/requests.rs`: `StreamRequest::kept_alive`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`, `session/play.rs`: the streams marked
