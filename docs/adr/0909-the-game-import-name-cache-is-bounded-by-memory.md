# 0909. The game database import's name cache is bounded by 32 MiB, first come first kept

Status: Accepted, 2026-12-12.

## Context
An import turns each player and event name into an id. It keeps the ids it has seen in a map, so
a name met again costs no SQLite statement. The map stopped at 1,000,000 names, a bound nobody
had measured, and kept whichever names came first.

Measured on 2026-12-12 (release build, Linux):
- A cached name of 15 bytes costs about 112 bytes (97 beside the name), so 1,000,000 names were
  some 112 MB, and an import keeps two such maps (players and events).
- A name that is not cached costs two statements, about 2 µs more than a cached one: small
  beside reading and indexing the game it belongs to.
- On a simulated stream of 20 million names drawn from 4 million players by a Zipf law, a
  first-come map keeps the frequent names as well as one that keeps the most recent: frequent
  names arrive early. With s = 1, 262,144 names first come hit 76% of lookups, two generations
  of 131,072 recent names 73%, and 1,000,000 first come 86%.

## Decision
Each map keeps names, first come first kept, until it holds `NAME_CACHE_BYTES` (32 MiB),
counting each name's length plus `CACHED_NAME_OVERHEAD` (97 bytes); after that a new name is
looked up in its table.

## Consequences
An import's name maps take at most 64 MiB together, about 300,000 names each at 15 bytes. A file
with more distinct names than that imports a little slower, not with more memory.

## Where
- `crates/kchess-core-gamedb/src/gamedb/import.rs`: `NAME_CACHE_BYTES`, `CACHED_NAME_OVERHEAD`, `Names`
