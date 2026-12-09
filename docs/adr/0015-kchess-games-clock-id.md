# 0015. A Game history id falls back to the clock when the system has no randomness

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Game history ids are version 4 UUIDs drawn from `getrandom`. When the system cannot give random bytes, a clock-based id is still unique enough for one profile's history.

## Decision
`new_id` uses the nanoseconds since the epoch as the 16 bytes when `getrandom::fill` fails, then sets the version and variant bits as for a random id.

## Consequences
Saving a game never fails for lack of randomness. A fallback id is not random, only unique within one profile's history; ids must not be relied on as unguessable.

## Where
- `crates/kchess-games/src/history.rs`: `new_id`
