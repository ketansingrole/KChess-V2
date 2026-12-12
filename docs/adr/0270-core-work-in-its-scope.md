# 0270. Every task the core spawns belongs to its scope, and closing the core stops it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Background work (a watch of the accounts, a download's progress, a sync a call left running) was
spawned detached with `tokio::spawn`, and could outlive the core it wrote to.

## Decision
A core's `Scope` owns every task spawned while one of its calls runs, or from such a task:
`Scope::run` and `Scope::enter` set it as a task-local, and `tasks::spawn` (or `spawn_on`, for
code holding a runtime's handle) spawns into the current scope. `Scope::close` aborts every task
still running and waits for each to end; a task spawned after the close is aborted at once. Code
outside any scope (a test of one service, the core still opening) spawns on its own, as
`tokio::spawn` does; that is the one detached spawn.

## Consequences
No source of the core spawns with `tokio::spawn`, `tokio::task::spawn` or a runtime's `spawn`
outside its tests; `the_core_spawns_only_in_its_scope` fails on one. The scan finds a source's
test module whatever its line endings: a Windows checkout ends lines with `\r\n`, and a search
for a `\n`-joined `#[cfg(test)]` header once missed it there, counting tests' spawns as the
core's (`a_sources_tests_are_found_whatever_its_line_endings`).

The scans that hold this read every crate of the core by name (ADR 0661).

## Where
- `crates/kchess-core-base/src/tasks.rs`: `Scope`, `spawn`, `spawn_on`,
  `the_core_spawns_only_in_its_scope`, `a_sources_tests_are_found_whatever_its_line_endings`
- `crates/kchess-core-base/src/source_scan.rs`: `before_tests`, `core_sources`, `lines_matching`,
  `chains_matching`
