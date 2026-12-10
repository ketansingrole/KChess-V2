# 0023. A poisoned mutex is used, not propagated

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Google's Rust style guide says never to reach inside a poisoned mutex. In KChess a panic in spawned work is logged and reported as a failure and the process keeps serving, so a lock that every later request shares (the Lichess counters, an engine's pipes, the online state, a frontend's connection) must not fail them all.

## Decision
`lock` returns the guard even when a holder panicked (`PoisonError::into_inner`).

## Consequences
Every holder of such a lock must leave its data whole between statements, so what a panic leaves is usable.

A SQLite lane's connection slot keeps the lock but not its data: a call that panicked holding it
may have left its transaction open, and a failed ROLLBACK leaves one open too, so
`usable_connection` drops the connection (SQLite rolls the transaction back) and the next call
opens the file again.

## Where
- `crates/kchess-host/src/lib.rs`: `lock`
- `crates/kchess-core-store/src/store/sql.rs`: `usable_connection`
