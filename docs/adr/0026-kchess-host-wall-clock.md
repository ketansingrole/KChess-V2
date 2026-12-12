# 0026. Saved and shown times read the wall clock in kchess-host; deadlines use a monotonic clock

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
What the core saves and what a frontend shows as "how long ago" need the wall clock, which can be set before the epoch; deadlines and elapsed times must not jump with it.

A test can stop Tokio's clock and move it on (`#[tokio::test(start_paused = true)]`), so a retry, a
backoff or a deadline runs at once and the same way every run. `std::time::Instant` does not move
with that clock: a deadline on it passes in real time while the rest of the test stands still.

## Decision
`now_ms` gives milliseconds since the Unix epoch, 0 for a clock set before it; deadlines and elapsed times are measured on a monotonic clock instead (`kchess_core_base::time`).

In the core, every deadline, timeout and elapsed time uses `tokio::time::Instant`, `sleep` and
`timeout`, never `std::time::Instant`, and a test in `kchess-core-base` scans the core's sources and
fails on `std::time::Instant`.

## Consequences
Do not measure durations with `now_ms`.

A source of the core that must read the real clock is a decision of its own and changes the scan.

## Where
- `crates/kchess-host/src/lib.rs`: `now_ms`
- `crates/kchess-core-lichess/src/lichess/lookups.rs`: `PositionLookups::new`
- `crates/kchess-core-base/src/time.rs`: `the_core_measures_time_on_one_clock`
