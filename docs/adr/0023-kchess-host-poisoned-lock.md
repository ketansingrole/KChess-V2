# 0023. A poisoned mutex is used, not propagated

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Google's Rust style guide says never to reach inside a poisoned mutex. In KChess a panic in spawned work is logged and reported as a failure and the process keeps serving, so a lock that every later request shares (the Lichess counters, an engine's pipes, the online state, a frontend's connection) must not fail them all.

## Decision
`lock` returns the guard even when a holder panicked (`PoisonError::into_inner`).

## Consequences
Every holder of such a lock must leave its data whole between statements, so what a panic leaves is usable.

The core reaches a poisoned lock one way, through `lock`: no source of the core names
`PoisonError` or locks a `std::sync::Mutex` by hand (a `.lock()` not awaited and not a type's own
`self.lock()`), and `the_core_reaches_a_poisoned_lock_only_through_lock` fails on one. The core
once recovered a poisoned lock three ways: reaching inside (since #696, only through `lock`),
skipping the work (`.lock().ok()`, `if let Ok(..) = ….lock()`), which left a closed watch running
and a profile claimed for good, or failing every later call (`.map_err`). A lock held as the
`Result` `lock()` returns (`let _turn = m.lock();`) is found too. The store's connection is the
one lock with a policy of its own: a call that panicked holding it may have left its transaction
open, so `usable_connection` drops the connection instead.

## Where
- `crates/kchess-host/src/lib.rs`: `lock`
- `crates/kchess-core-base/src/tasks.rs`: `lock`, `the_core_reaches_a_poisoned_lock_only_through_lock`
A SQLite lane's connection slot keeps the lock but not its data: a call that panicked holding it
may have left its transaction open, and a failed ROLLBACK leaves one open too, so
`usable_connection` drops the connection (SQLite rolls the transaction back) and the next call
opens the file again.

## Where
- `crates/kchess-host/src/lib.rs`: `lock`
- `crates/kchess-core-store/src/store/sql.rs`: `usable_connection`
- `crates/kchess-standin/src/lichess.rs`: `Handle::lock`
- `crates/kchess-core-base/src/profile_lock.rs`: `ProfileClaim::release`,
  `a_poisoned_claim_is_still_released` (a release that skipped a poisoned lock once left the OS
  lock held, and the profile said a core was running there until the process ended)
