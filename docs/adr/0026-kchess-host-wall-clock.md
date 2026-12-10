# 0026. Saved and shown times read the wall clock in kchess-host; deadlines use a monotonic clock

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
What the core saves and what a frontend shows as "how long ago" need the wall clock, which can be set before the epoch; deadlines and elapsed times must not jump with it.

## Decision
`now_ms` gives milliseconds since the Unix epoch, 0 for a clock set before it; deadlines and elapsed times are measured on a monotonic clock instead (`kchess_core_base::time`).

## Consequences
Do not measure durations with `now_ms`.

## Where
- `crates/kchess-host/src/lib.rs`: `now_ms`
- `crates/kchess-core-lichess/src/lichess/lookups.rs`: `PositionLookups::new`
