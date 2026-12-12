# 0603. A knight-paths run keeps a best per level and length, and only when timed

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The Knight paths drill asks for the knight to reach a marked square in the fewest jumps; the
shortest path is worked out by the rules and told up front. Harder levels draw goals that need
more jumps, so scores at different levels are not comparable. An untimed run's score only grows
with the time taken, so it measures patience, not skill.

## Decision
Each level has a record name (`easy`, `medium`, `hard`) paired with its label and its range of
shortest-path jumps in `LEVELS`, and a run's best is kept under that name and the run's length
(`KnightPaths::record_variant`). `KnightPaths::finish` saves nothing for an untimed run.

## Consequences
The record names are stored with each run, so renaming one loses its history. A new level needs
its own record name.

## Where
- `crates/kchess-page-practice/src/knight.rs`: `LEVELS`, `KnightPaths::record_variant`, `KnightPaths::finish`
