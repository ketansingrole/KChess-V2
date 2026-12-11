# 0213. Each SQLite file of the core is used through one lane: one connection, one call at a time

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`kchess.db` and `puzzles.db` are each read and written by many async callers. SQLite work blocks,
so it cannot run on an async executor thread, and a future a caller drops must not cancel a write
half way nor let a close release the file under running work. One connection serializes all of a
file's work, so one slow call holds up every read behind it, including reads whose caller has
already given up (a search typed one letter later used to count every game of the first letter's).
Every distinct closure handed to `tokio::task::spawn_blocking` compiled its own copy of tokio's
blocking task: 133 copies in the service's build.

## Decision
A `Lane` owns one connection, opened on first use. Async calls (`Lane::run`,
`Lane::run_stoppable`, `Lane::run_admitted`) wait for the lane's one-permit semaphore, then run on
a blocking worker that owns the permit and a `TaskTracker` token, so the work ends even if the
awaiting future is dropped. The work is boxed as one `Box<dyn FnOnce() + Send>` job whose answer
comes back over a oneshot channel, so the blocking task is compiled once; a job that panicked
sends no answer and the call fails with the lane's `stopped` message. `run_admitted`'s `prepare`
runs at admission on the caller's task, so a write that is only wanted while its caller is still
current checks that after waiting its turn. `Lane::run_here` runs on the calling thread and must
never be called on an executor thread.

A call slower than `SLOW_CALL` (500 ms) is logged with its caller's location.

A read its caller may give up on runs through `Lane::run_stoppable`: its stop flag is installed in
the lane's `Watched` slot for the length of the call, and the connection's progress handler reads
it every `STEPS_BETWEEN_LOOKS` (1,000) SQLite steps, an atomic read each time. The handler only
stops a statement when it gets the slot with `try_lock` and finds a raised flag, so a call made any
other way never stops. One stopped before admission never starts; one stopped mid-statement fails
with `CoreError::aborted`. A connection opened for one read of its own uses `stop_when` instead.

`Lane::close` refuses new work, waits for the admitted work, then releases the file; a close that
began while the file was being opened keeps it released.

## Consequences
Nothing may hold a lane's connection outside a lane call. Work added to a lane must not need
async, and code that must not wait behind other storage calls needs its own connection. Changing
the boxed job back to a generic closure multiplies the blocking task's code by the kinds of work.

## Where
- `crates/kchess-core-store/src/store/sql.rs`: `Lane`, `Lane::run_admitted`, `Lane::run_here`, `Lane::run_stoppable`, `Lane::close`, `stop_when`, `SLOW_CALL`, `STEPS_BETWEEN_LOOKS`
- `crates/kchess-core-store/src/store/mod.rs`: `Database`
- `crates/kchess-core/src/puzzles/mod.rs`
