# 0087. The simulated arena's start is sent on the wall clock so it ends a minute after its pairing stops

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess sends an arena's start and length (`startsAt`, `minutes`) instead of its end, and the
core locks help for a joined arena until that end. Those times are on the wall clock, which stands
still in a simulation while tokio's paused clock runs, so an end written from fixed wall-clock
times would pass at once, or never, on the paused clock.

## Decision
`Event::arena_detail` computes `startsAt` from the wall clock now plus the time left until pairing
ends on the paused clock, plus a minute, minus the arena's length in whole minutes (one more than
its pairing length). The arena therefore ends, seen from now, as its pairing does on the paused
clock and a minute later.

## Consequences
The core's help lock outlasts the arena's pairing in every simulation. A change to how the arena
reports its times must keep its end after the last pairing.

## Where
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Event::arena_detail`
