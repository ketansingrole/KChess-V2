# 0532. An engine slot asks whether its work is cancelled under its lock, and closes when dropped

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Computer moves, analysis, review and the Lichess engine provider each keep one engine process in
an `EngineSlot`, reused while it runs the same executable and is healthy, and closed by an idle
countdown once released.

The memory test `analysing_clients_leaving` failed on CI macOS on 2026-11-21 with this sequence:
an analysis located its engine and saw it was still wanted; its client then left, which cancelled
the work and closed the slot while nothing was in it yet; then the analysis opened the slot. A new
engine started, and an idle countdown kept it alive after the client had gone. The cancellation
check had been made before taking the slot's lock, so a stop could fall between the check and the
open.

A slot can also be dropped while counting down (the analysis of a client that left, its last work
ended). The countdown's task holds only a weak reference, so without a close on drop it would stay
alive for the whole idle period holding nothing.

## Decision
`EngineSlot::open` takes a `cancelled` check and asks it under the slot's lock, refusing as
aborted when the work is no longer wanted. Every stop cancels its work before it closes the slot,
so a stop either finds the new engine open and closes it, or the open refuses.

Dropping an `EngineSlot` closes it: the engine stops and the idle countdown is cleared.

The review engine passes the review's `cancelled` flag to `EngineSlot::open`, so a review stopped
while its engine was being located closes the slot and does not find an engine opened afterwards.

## Consequences
- A stop must cancel its work before it closes the slot, never the other way round.
- `cancelled` must take no lock that a stop holds while it closes the slot:
  `Search::stop_engine` holds its own state's lock when it closes its warm slot.
- `EngineSlot::release` with no engine open starts no countdown.
- The test `work_stopped_before_it_opens_the_engine_starts_none` replays the failing sequence.

## Where
- `crates/kchess-core-engine/src/engine/slot.rs`: `EngineSlot::open`, `EngineSlot::release`,
  `Drop for EngineSlot`, test `work_stopped_before_it_opens_the_engine_starts_none`
- `crates/kchess-core-engine/src/engine/search.rs`: `Search::stop_engine`
- `crates/kchess-core-engine/src/engine/review/search.rs`: `open_engine`
