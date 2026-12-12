# 0560. Time use counts no increment on a side's first move, and short of time is under a tenth of the start

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Insights tells a game's time apart by phase from its PGN: the `TimeControl` header and the
`[%clk h:mm:ss]` comment after each move, which Lichess and Chess.com both write. Neither site
adds the increment after a side's first move, so the clock after that move is the starting time
less only what was spent. A `TimeControl` names its start and increment in whole seconds, far
under the range an `f64` holds exactly.

## Decision
`time_control` reads a real-time control as its start and increment in seconds, and refuses
correspondence, periods and a clock that starts at nothing. `TimeUse` holds the start and
increment in seconds, and `clocks` the mover's clock in seconds after each ply of the main line,
`None` where the PGN gives none. `TimeUse::before` is the starting time for each side's first ply
and the side's previous clock after that; `TimeUse::spent` adds the increment only from ply 2 on.
`middlegame` and `endgame` are the plies where `phase_starts` in `crates/kchess-domain/src/review.rs`
says those phases begin, `clocks.len()` when a phase is never reached, and `TimeUse::phase`
answers an index of `PHASES`. `TimeUse::short_before` counts a side as short of time when its
clock before a ply is under a tenth of the starting time.

## Consequences
Time spent on a first move is never inflated by an increment the sites did not give. The phase
index and `PHASES` must keep the same order, as the Insights store indexes its per-phase sums by
it. The tenth is a chosen threshold, not one measured against how players fare; changing it
changes every stored Insights report's short-of-time figures.

## Where
- `crates/kchess-domain/src/time_use.rs`: `TimeUse`, `TimeUse::before`, `TimeUse::spent`,
  `TimeUse::phase`, `TimeUse::short_before`, `PHASES`, `time_control`
- `crates/kchess-core-store/src/store/insights.rs`
