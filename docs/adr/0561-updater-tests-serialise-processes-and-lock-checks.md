# 0561. Updater tests that start processes or check a lock is free run one at a time

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The updater's tests run in parallel threads of one process. A process another test starts holds
a copy of this process's open files until it runs its program, so for a moment it shares any file
lock a test holds. A test that drops a lock and then checks it is free can find it still held.

## Decision
Every test that starts a process, and every test that checks a lock is free once dropped, holds
the `PROCESSES` mutex (through `processes()`) for its whole run, so none of them overlap.

## Consequences
A new updater test that starts a program or checks a lock's release must take `processes()`
first, or it fails now and then. Those tests run one after another.

## Where
- `crates/kchess-updater/src/tests.rs`: `PROCESSES`, `processes`,
  `each_running_app_keeps_its_own_downloads`, `old_kept_downloads_are_removed`
- `crates/kchess-updater/src/tests/tools.rs`
