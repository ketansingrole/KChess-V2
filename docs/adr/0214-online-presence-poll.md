# 0214. Players' presence is polled every five seconds during a real-time game only

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The connection panel shows Lichess's view of both players' connections and recent round trips.
A correspondence game moves about once a day, so its presence is not worth asking for.

## Decision
While a real-time game is played, presence is asked every `PRESENCE_EVERY` (five seconds), one
request at a time, keeping the last `LATENCY_KEPT` round trips. A failed poll keeps the last
reading.

## Consequences
Presence costs one request per five seconds per live game; a correspondence game sends none.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState::poll_presence`, `PRESENCE_EVERY`
