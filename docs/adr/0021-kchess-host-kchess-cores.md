# 0021. Work sized by core count reads KCHESS_CORES, which CI-like runs set to 2

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Work that grows with the core count can be fast on a developer's machine and slow in CI: a lookup that started a thread per core took 7.8 s on a 10-core Mac and 61–124 s on a Windows runner (#487).

## Decision
`cores` gives the machine's core count, or fewer when `KCHESS_CORES` asks; `cargo xtask check-fast --slow` sets it to 2, as a CI runner has.

## Consequences
Code that sizes work by cores (a game-database lookup's readers, the engine's search threads) reads `kchess_host::env::cores`.

## Where
- `crates/kchess-host/src/env.rs`: `cores`
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `readers`, one reader for each `BATCH` of games, up to the core count
