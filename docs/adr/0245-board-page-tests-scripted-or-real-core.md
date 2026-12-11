# 0245. Board and page tests run over a scripted core on GPUI's clock, or a real core waited for in real time

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The board's tests and the pages' tests need the app as a board page needs it: Settings, the
accounts, the live Lichess game, the game databases, the theme and voice, and a window. A real
core (feature `real-core`) answers on its own Tokio threads, so a test over it must let real time
pass; a test that only moves GPUI's clock never sees its answers. A scripted core
(`kchess_ui_app::scripted::Script`) answers on GPUI's executor when the test says, with no core
built, so it is deterministic and needs no real time. The core reads the accounts itself as it
starts, and that read replaces whatever a test set before it landed. The core's startup check for
a Lichess game left running ends at once on a profile with no account, and engine help stays
locked until it ends.

The scripted core runs no core, so nothing answers on another thread or in real
time: an answer is ready once the executor runs (`run_until_parked`), and the test decides the
order answers and events arrive in (`Script::hold`, `Script::emit`). The crates the app is built
from test their pages against it without building the core.

The app crate's own helpers follow the same split. A real core started with
`start_core_delivering` sends its events (such as the engine-help lock lifting once its startup
check ends) from the core's threads, so only a test that waits in real time (`allow_parking`)
receives them. GPUI opens a window on a later turn of its loop, so a test must run the loop before
the window exists.

## Decision
`Started::scripted` and `Started::scripted_bare` start a scripted core that answers
`resumeOnline` with no game and `assistanceStatus` with help allowed, as a fresh profile's core
does; every other call fails until the test scripts it. `Started::new`, `Started::with_lichess`
and `Started::bare` start a real core and allow the executor to park. `Started::wait_within` polls
every 5 ms, sleeping that long in real time only over a real core (`answers_in_real_time`), and
fails after its limit: 30 s for `wait_for`, as the app's end-to-end harness waits, and 10 s for
`wait_for_engine_help`, so a board that never lifts the lock fails before the runner's timeout.
`Started::with_account` waits for the core's own read of the accounts before setting its own.
The `_bare` variants leave the app's live game to tell the pages what they know of it; the others
stand in for it with `follow_assistance`.

A call nobody scripted fails, as a core that cannot answer it would, and its method
is listed in `Script::unscripted`, so a test sees what a page asked that it did not expect. Each
call's answer is made by its handler when the call is made, in call order, and its arguments are
recorded as the core's checks read them (`Script::calls`, `Script::count`). A call its own check
refuses is answered with that refusal and is neither recorded nor handled. `Script::changed_elsewhere`
sends `ProfileChanged` with an origin other than the scripted app's own (`CONNECTION`), so views
read again as they would after another client's write.

`stepped_until` runs the executor until parked, looks at the condition, and sleeps
10 ms in real time between looks, returning at the first look that holds; `wait_in_real_time`
fails the test, naming what it waited for, after `REAL_TIME_LIMIT` (30 s), a ceiling for a
condition that never comes, not a pause. `open_window` runs the loop until parked once after
asking for the window and fails if the window has not opened by then.

## Consequences
A new wait in these tests goes through `wait_within`, so it advances GPUI's clock and, over a
real core, real time. A test that sets state the core also loads must wait for the core's load
first, or its state is replaced.

## Where
- `crates/kchess-ui-board/src/testing.rs`: `Started`, `Started::scripted`, `Started::scripted_bare`, `Started::scripted_core`, `Started::bare`, `Started::wait_for`, `Started::wait_within`, `Started::wait_for_engine_help`, `Started::with_account`
- `crates/kchess-ui-app/src/scripted.rs`: `start`
- `crates/kchess-ui-app/src/tests.rs`: `TestCore`, `start_core_delivering`
- `apps/gpui/src/e2e/mod.rs`: `TIMEOUT`, `POLL`
- `crates/kchess-ui-app/src/scripted.rs`: `Script`, `Script::request`, `Script::unscripted`, `Script::changed_elsewhere`, `CONNECTION`
- `crates/kchess-ui-app/src/tests.rs`: `stepped_until`, `wait_in_real_time`, `REAL_TIME_LIMIT`, `open_window`
