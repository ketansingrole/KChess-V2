# 0212. Closing a SQLite file leaves its write-ahead log for the next open

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Closed, a WAL connection checkpoints its log into the database and flushes both to disk. On a
loaded Windows CI runner one flush took 1.3 to 1.4 s and each close 1.6 to 1.9 s (measured
2026-11-25 and 2026-11-26). The core's close releases `puzzles.db` and then `kchess.db`, so it
took over 2 s, and as long as 22 s under more load, overrunning its 2 s
(`engine_admission::close_drains_and_cancels_a_pending_analysis_start`).

## Decision
Each lane connection is opened with `SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE` (`release_without_checkpoint`).
The log stays beside the database: its transactions are committed, the next open reads them back,
and the checkpoints SQLite runs as the log grows still copy it into the database during the
session. `journal_size_limit` is `WAL_KEPT` (4 MiB), so once a checkpoint has emptied the log one
large transaction does not leave a large file behind.

## Consequences
With `synchronous = NORMAL` a commit is never flushed, so a power cut just after a close may lose
that session's last writes, as it could during the session; it never corrupts the file. The `-wal`
file stays on disk after a close, and the test `a_closed_lane_leaves_its_log_for_the_next_open`
holds that the next open reads its writes.

The core test `closing_leaves_the_write_ahead_logs_for_the_next_open` holds that closing the core
leaves both `kchess.db-wal` and `puzzles.db-wal` behind, and that the reopened core reads the
session's writes back from them.

## Where
- `crates/kchess-core-store/src/store/sql.rs`: `release_without_checkpoint`, `WAL_KEPT`, `a_closed_lane_leaves_its_log_for_the_next_open`
- `crates/kchess-core/tests/core/core_close.rs`: `closing_leaves_the_write_ahead_logs_for_the_next_open`
