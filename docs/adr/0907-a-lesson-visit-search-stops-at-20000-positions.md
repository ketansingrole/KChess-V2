# 0907. A lesson's visit search stops at 20,000 positions, and says so

Status: Accepted, 2026-12-12.

## Context
A visit step asks the player to land on every marked square within a number of moves, the other
side standing still. Its hint and the course check search breadth-first over (board, squares
reached) pairs. The search stopped at 200,000 positions, a figure nobody had measured, and gave
the same answer as a walk that does not exist, so the course check reported a costly step as
"the squares cannot all be reached" and the hint went quiet.

Measured on the course data (release build, 2026-12-12): the largest visit step (Bishop, four
squares in four moves) looks at 1,813 positions in 1.7 ms; every other step looks at fewer than
820. A position costs about a microsecond.

## Decision
- `shortest_visit` answers `Visit::Found`, `Visit::Unreachable` or `Visit::TooCostly`.
- It stops at `MOST_VISIT_STATES`, 20,000 positions: about eleven times the course's largest
  step, some 20 ms on a fast machine, which a hint may cost.
- The course check reports a step past it as too costly for a hint, not as unreachable; the
  hint gives none.
- A test holds every course visit step to a tenth of the cap, so a new step that nears it fails
  there first.

## Consequences
A lesson step that needs more than 20,000 positions is refused by the course check; split it or
raise the cap with a new measurement.

## Where
- `crates/kchess-domain/src/training/lessons.rs`: `Visit`, `MOST_VISIT_STATES`, `shortest_visit`, `visit_problems`, `hint`
