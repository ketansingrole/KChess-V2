# 0546. Each service writes to the core through one ordered writer off the UI thread, whose quit flush retries refused writes and whose read flush does not

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
View preferences, Settings, the games played and the study library each send writes to the core
that must land in the order they were made. The app must be able to wait for those writes while it
quits, when the UI thread may no longer run. A read of the profile started before this app's own
writes are answered would show the profile as it was before them. A write the core refuses is kept
by the service to try again, and a failure reloads the profile: if that reload retried the refused
writes, a write that keeps failing would reload in a loop. When the app quits without waiting for a
flush, nobody is left to hear its answer.

## Decision
- `Writer` queues every write and flush on one channel, read in order by `write_in_order` on a
  background task (`Writer::start`), so writes also finish while the app quits.
- Each service says what a write is and how its answer is kept (`Store`): `Store::write` sends a
  write and keeps a refused one to try again until a later write replaces it; `Store::flush`
  answers once every write before it is answered, sending the refused ones again first only when
  asked to retry, then says why one is still unsaved.
- `Writer::flushed` retries refused writes: it is what the app waits for before it quits.
  `Writer::written` leaves refused writes as they are: it is what a read of the profile waits for,
  so it never shows the profile from before this app's writes, and a failure's own reload never
  retries in a loop.
- A flush whose caller stopped waiting is answered into nothing; a flush sent after the task
  stopped answers with the service's own closed error.

## Consequences
A service's writes must all go through its `Writer`, or they lose their order and the quit no
longer waits for them. A reload must wait for `written`, never `flushed`. A `Store` must keep a
refused write until a later write replaces it, or the quit cannot report it.

## Where
- `crates/kchess-ui-app/src/writer.rs`: `Store`, `Queued`, `Writer`, `Writer::start`,
  `Writer::flushed`, `Writer::written`, `write_in_order`
- `crates/kchess-ui-app/src/prefs.rs`, `crates/kchess-ui-app/src/settings.rs`,
  `crates/kchess-ui-app/src/played.rs`, `crates/kchess-ui-app/src/studies.rs`: each service's `Store`
