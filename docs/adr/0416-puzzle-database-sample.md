# 0416. The puzzle database keeps a seeded reservoir sample per rating bucket, theme and opening family

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess publishes every rated puzzle as one CSV; KChess streams it once
and stores only a sample (`puzzles.db`) for Storm, Streak, Rush and offline practice. Opening
pages also offer puzzles offline, by the opening family that is the first key of a row's
`OpeningTags`. Building a `DbPuzzle` for every row of the file would allocate for rows nearly all
of which are dropped. The reservoirs are indexed by theme names and rating buckets: short keys
that come from Lichess's file, not from a party that could choose them to collide.

## Decision
`Sampler` keeps one reservoir (uniform random sample of a stream of unknown length) per 50-point
rating bucket, per theme and per opening family (`PER_OPENING` puzzles each, so every opening
page can offer some offline). A reservoir's `offer` counts the row and draws its random number
before the row exists; the row is built only when some reservoir keeps it, and is then placed
at once, so every reservoir's length, and so the random draws that follow, are exactly what they
would be had every row been built. Kept rows are shared (`Rc`) between the reservoirs that keep
them. The reservoir maps hash with FNV-1a (`Fnv`) rather than the standard library's
DoS-resistant hasher.

## Consequences
A change to `Sampler::add_bytes` or `Reservoir::offer` must keep one draw per row a full
reservoir sees and place a built row before the next offer; otherwise the same seed keeps a
different sample. The FNV hasher is only fit for keys taken from the trusted Lichess file: a map
keyed by text from elsewhere must not reuse `FastMap`.

## Where
- `crates/kchess-domain/src/puzzle.rs`: `Sampler`, `Sampler::add_bytes`, `Reservoir::offer`,
  `PER_OPENING`, `Fnv`
- `crates/kchess-core/src/puzzles/mod.rs`: the download that feeds `Sampler`
