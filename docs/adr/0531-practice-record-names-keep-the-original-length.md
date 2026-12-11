# 0531. A practice run at its drill's original length keeps the drill's original record name

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The timed practice drills (Coordinates, Knight, Visualise) first had one fixed length each, and
their bests were saved under a record name without a length. Choosing a length came later, and a
score over a longer run is not comparable with one over a shorter run, so each length needs its
own best. Renaming the records of the original length would leave the bests already saved under
the old name behind.

## Decision
`record_variant` names a run's record by the drill's base name alone when the run has the drill's
original length (its `DEFAULT_SECONDS`), and by the base name with the length in seconds
otherwise (`find`, `find-120s`).

## Consequences
A drill's `DEFAULT_SECONDS` is part of its stored record names: changing it moves the bests of
both the old and the new default to other names. A new drill can pick any default, but must keep
it once runs are saved.

## Where
- `crates/kchess-page-practice/src/run.rs`: `record_variant`
- `crates/kchess-page-practice/src/coordinates.rs`: `DEFAULT_SECONDS`, `Coordinates::record_variant`
- `crates/kchess-page-practice/src/knight.rs`: `DEFAULT_SECONDS`, `KnightPaths::record_variant`
- `crates/kchess-page-practice/src/visualise.rs`: `DEFAULT_SECONDS`, `Visualise::record_variant`
