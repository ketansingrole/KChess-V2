# 0644. Network usage is counted in memory per account and kind, and written at most every five seconds

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Every request the Lichess policy and the downloads make is counted (`Meter::count`), so a write
to `kchess.db` per request would put a database write on every network call. An account whose
epoch moved on (it was removed or signed out) must stop being counted: the Lichess policy drops
its traffic before counting it, but what was counted earlier may still be waiting. Some counts
arrive from code that runs without a Tokio runtime, where no timer can be started.

## Decision
- `UsageBatch::record` adds each count to an in-memory cell keyed by the lower-cased account and
  the kind. The first count starts a timer of `FLUSH_EVERY` (five seconds) that writes every
  cell; later counts join that batch.
- Without a runtime, `record` writes the cells at once (`flush_sync`).
- A failed write drops the batch and logs a warning; it is not retried.
- `UsageBatch::report` writes what is pending before it reads the stored report, so a report
  includes every count made before it was asked for.
- `UsageBatch::forget` drops the pending cells of the given accounts, called when their epoch
  moves on (`Services::forget_usage`).
- `UsageBatch::reset` clears the pending and the stored counters; `UsageBatch::close` stops the
  timer and drops what is pending.

## Consequences
Up to five seconds of counts, and a batch whose write failed, can be lost when KChess quits or
the database refuses a write: the counters are an estimate, not a ledger. A new reader of the
stored counters must flush first, as `report` does.

## Where
- `crates/kchess-core-store/src/usage.rs`: `UsageBatch`, `UsageBatch::record`,
  `UsageBatch::flush`, `UsageBatch::report`, `UsageBatch::forget`, `UsageBatch::reset`,
  `UsageBatch::close`, `FLUSH_EVERY`
- `crates/kchess-core-lichess/src/lichess/services.rs`: `Services::forget_usage`
