# 0499. A Visualise run keeps a best per level and length, and only when timed

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Visualise drill reads the next moves of a famous game, from two to eight plies by level, and
asks one question on where they lead. Longer readings are harder, so scores at different levels
are not comparable. An untimed run's score only grows with the time taken, so it measures
patience, not skill.

## Decision
Each level has a record name (`level-1` to `level-5`) paired with its label in `LEVELS`, one for
each of `LEVEL_PLIES`, and a run's best is kept under that name and the run's length.
`Visualise::finish` saves nothing for an untimed run.

## Consequences
The record names are stored with each run, so renaming one loses its history. A level added to
`LEVEL_PLIES` needs its own record name, which the array length of `LEVELS` enforces.

## Where
- `crates/kchess-page-practice/src/visualise.rs`: `LEVELS`, `Visualise::record_variant`, `Visualise::finish`
- `crates/kchess-domain/src/training/visualise.rs`: `LEVEL_PLIES`
