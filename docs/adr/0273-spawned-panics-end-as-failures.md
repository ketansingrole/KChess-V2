# 0273. Spawned work that panics ends the way failed work does

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
tokio catches a spawned task's panic and drops the task. A loop that reports its own end (a
stream's last state, an engine's failure) would then stop silently and leave its owner waiting
for an end that never comes. The panic hook (`crates/kchess-core-base/src/panics.rs`) has
already logged the panic and where it happened.

## Decision
`caught` runs work and turns a panic inside it into `Err(Panicked)`; `spawn_guarded` spawns
detached work in its scope and runs an `on_panic` closure when the work panics, so the owner
reports the end itself. `Panicked` carries nothing: the log already says where.

## Consequences
Work whose owner waits for its end is spawned through `spawn_guarded` or awaited through
`caught`, and its `on_panic` reports the end as a failure would. Neither logs the panic again.

## Where
- `crates/kchess-core-base/src/tasks.rs`: `Panicked`, `caught`, `spawn_guarded`
