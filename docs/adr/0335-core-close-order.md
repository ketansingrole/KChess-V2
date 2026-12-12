# 0335. A closing core stops its writers before the files they write, and lets go of the profile last

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Closing the core must stop every part of it before the keychain, the database and the profile's
lock are let go, and some parts cannot simply be cancelled:

- A call that is closing may still need the frontend's answer to a capability request (a file
  dialog, the keychain), while every other event from a closed core must stop reaching the
  frontend.
- A ChatGPT login renewal that OpenAI is answering uses up the old refresh token: cut off before
  its save, the new token is lost and the sign-in with it.
- Serving engines to Lichess may be resuming from the saved state at startup while the core
  closes; stopped without waiting, the resume could start serving again afterwards.
- The voice model's preparation and a tablebase download write into the profile's folders.
- On a busy Windows runner (2026-11-10) the stopped analysis was still current after `close`
  returned, its final `interrupted` update not yet sent.
- The keeper of "Your games" is a task in the core's scope: aborted by the scope's close it
  would be cut off mid-pass, and its close would log the cancellation as a failure.
- Work the calls left running, which no service ends, writes to the usage log and the database.

## Decision
`GatedHost` passes logs and `CoreEvent::HostRequest` always, and every other event only while the
core is not closed. `Core::shutdown`, run once by `close`, marks the core closed, then:

1. stops new ChatGPT renewals and waits for those started (`close_renewals`, `renewals.wait()`),
   while the keychain and the database are still open;
2. stops the engine provider under `provider_edits`, so a resume in progress finishes first and
   then sees the core closed;
3. waits for the voice model's preparation and the tablebase download to stop writing;
4. cancels what is in flight, closes the engines, and waits for the stopped analysis to settle,
   bounded by `SETTLE_DEADLINE` (with its engine gone it ends at once);
5. closes the game databases (`gamedb.close`) before `scope.close`, so the keeper, already told to
   stop, ends on its own;
6. closes the scope before the usage log and the database, then runs the `before_release` hooks,
   erases the profile if asked, and releases the profile's lock.

## Consequences
A new part of the core that writes files or holds a token must stop in `shutdown` before what it
writes to closes. Reordering these steps can lose a ChatGPT login, restart serving after close,
log a spurious failure, or leave an analysis running after `close` returns.

A call after `close` is refused with "The KChess core is closed.": no analysis runs, and the
database is not opened again, even when its file is gone. Closing twice is harmless, and a closed
core lets another open the profile.

## Where
- `crates/kchess-core/src/facade.rs`: `GatedHost`, `Core::close`, `Core::shutdown`
- `crates/kchess-core/src/ai.rs`: `close_renewals`
- `crates/kchess-core/src/facade/lichess_engines.rs`
- `crates/kchess-core-engine/src/engine/bridge.rs`: `SETTLE_DEADLINE`
- `crates/kchess-core/tests/core/core_close.rs`: `a_closed_core_refuses_later_calls_and_reopens_nothing`,
  `closing_twice_is_harmless_and_frees_the_profile`
