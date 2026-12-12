# 0692. The core's large downloads are addressed in one place, which a test origin replaces whole

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core downloads large files: the puzzle database, Lichess's broadcast and monthly game
archives, TCEC's latest release and its files, and the Syzygy endgame tablebases (Lichess's
mirror, each table under `3-4-5-wdl/` or `3-4-5-dtz/`). The app's end-to-end tests and
`cargo xtask bench` must never reach the real sources: they set a test origin
(`TestSwitches::lichess_origin`) and serve stand-ins over loopback HTTP from another process.
A download whose address is written where it is used would bypass the test origin.

## Decision
`Downloads::new` chooses every one of these addresses in one place, once, when the core starts:
each source's own address from `crates/kchess-upstream/src/sources.rs`, or, with a test origin,
the stand-in's path for it under that origin. The facades read the addresses from the core's
`Downloads`, never from the sources.

## Consequences
A new large download adds a field to `Downloads` with both its source and its stand-in path, and
the stand-in must serve that path. The stand-in's paths and these must change together.

## Where
- `crates/kchess-core/src/downloads.rs`: `Downloads`, `Downloads::new`
- `crates/kchess-core/src/core.rs`
- `crates/kchess-upstream/src/sources.rs`
- `crates/kchess-standin/src/lichess.rs`
- `crates/kchess-standin/src/lichess/archives.rs`
