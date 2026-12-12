# 0484. The battery reading never makes an engine lease wait

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
On battery power the engine scheduler gives a search at most two threads, and it asks for a fresh
battery reading before every lease. Reading the OS's power state is a blocking call, and an engine
lease (the computer's move, the analysis board, a review) must not be held up by it.

## Decision
- `Battery` keeps the latest reading in an atomic. `Battery::refresh` reads the OS on a blocking
  thread without waiting for the answer, and only one read is in flight at a time; outside a
  runtime, or once closed, nothing is read.
- The scheduler calls `Power::refresh` before each lease and uses whatever reading has already
  arrived. `Battery::start_refreshing` also reads every `REFRESH_EVERY` (15 s) while the core runs,
  until `Battery::close` or the battery is dropped.

## Consequences
The reading is stale-tolerant: after the computer is plugged in or unplugged, a lease admitted
before the next reading arrives uses the old one (at most two threads on battery until the
refresh). A change must never make lease admission wait on the OS.

## Where
- `crates/kchess-core-engine/src/engine/bridge.rs`: `Battery`, `REFRESH_EVERY`
- `crates/kchess-core-engine/src/engine/scheduler.rs`: `Power`, `Scheduler::acquire`
- `crates/kchess-core-base/src/power.rs`: `on_battery` (the blocking OS read `Battery::refresh`
  runs off the async workers; how each OS is read is ADR 0715)
