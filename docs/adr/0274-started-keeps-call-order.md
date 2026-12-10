# 0274. Work that must keep its caller's order starts before it is spawned

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A spawned task first runs whenever a worker picks it up, so two calls spawned one after the other
can start in either order: a stop sent to an engine before a start could reach it after the
start. Past tokio's cooperative budget for a task, a lock or a queue answers "not yet" without
taking a place in line, which would give the order away too.

## Decision
`started` polls `work` once on the calling thread, outside tokio's budget
(`tokio::task::unconstrained`) and with a no-op waker, so everything up to its first wait runs in
the order the caller made the calls. It hands back the rest as a future to await or spawn, which
polls `work` again with its own waker before it waits.

## Consequences
Whatever must take its place in line (a lock, a queue send) has to happen before the work's
first wait. The first poll runs on the caller's thread, so it must not block.

## Where
- `crates/kchess-core-base/src/tasks.rs`: `started`
