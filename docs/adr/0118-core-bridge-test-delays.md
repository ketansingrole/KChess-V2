# 0118. In tests, the app's core bridge delays answers and events in order, and closing it ends and waits for that work

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The core answers each call on its own threads, so on a loaded machine an answer can reach the app
after the answer to a later call, and events and answers can arrive in any spacing. Tests need to
reproduce that on purpose and still finish cleanly:

- A delay of the bridge's own that outlived `close` woke a GPUI task on a core thread after the
  test's executor was gone, and aborted the test binary.
- A spawned task's own output is stored only after its future is dropped, so an answer read from
  the delaying task could still be pending once `close` returned (seen on Linux CI).
- On Windows runners that ran the suite several times slower (2026-12-03), a core that overran its
  close deadline left an answer delayed by a minute still pending after `close` returned.
- A check's own report is an event the core sends before its answer; a view that saw the answer
  first would miss the report.
- The end-to-end tests (`Harness::settle`) let real time pass for the core's threads only while
  the app waits on something, and an event in flight must not make a call's count one off.
- A fast machine almost never shows answers and events out of order, but CI's runners did: a
  sync's answer that came after a follow dropped the followed player, and a download's last
  progress event arriving after its answer left the download showing as under way (#487).

## Decision
- `CoreBridge::hold` lets a test hold back the answers to one method until released, after the
  answers to later calls. The release sender is dropped only after it has released them, and
  `close` ends the wait.
- With `KCHESS_TEST_JITTER`, each answer is delayed by the next seeded delay (`jitter.rs`) and is
  never handed over before the events the core sent ahead of it (`Order::sent`, `Order::delivered`).
  Events are delayed in their order: each one's time is set as it comes and never before the one
  ahead of it, so a burst is not delayed by the sum of its delays. Events are taken and counted
  under the same lock `Order::sent` reads them under. The delivered-count watch ends only once no
  event will come.
- `KCHESS_TEST_JITTER=<ms>` (set by `cargo xtask check-fast --slow`) is the longest delay; unset,
  zero or not a number turns the delays off (`longest_delay`). The delays come from `SEED` when it
  is set, else from a fresh seed (`fresh_seed`, zero when the system gives none) that
  `Jitter::from_switches` prints into the test's own output, which is shown when it fails, so
  `SEED=<n>` gives a failing test the same delays again (the machine's own timing still varies).
- Answers and events draw from two separate generators: answers in the order the calls are sent,
  events in the order they come. The calls are sent from other threads, so sharing one sequence
  would interleave them differently each run; apart, a seed gives each the same sequence again.
- Calls in flight and delayed events are counted apart (`waiting` is their sum), so `waiting`
  is zero only when the app waits on nothing.
- The answer is handed over through a oneshot channel the delay fills before it ends, never read
  from the task's output.
- All the bridge's own work runs under a `TaskTracker` and a `closing` token. A call made after
  `close` is answered at once with "The KChess core stopped". `close` ends the bridge's own work
  whether or not the core closed in time: if it closed, its answers are waited for up to the
  deadline; if not, or they do not come, the `abandoned` token ends the waits for answers it may
  never give, and since every wait is then cancellable the final wait ends at once.

The scripted core holds answers the same way: `Script::hold` holds the answers to
one method, made as each call comes, until the test releases them (`Hold::release_one` by place,
oldest first at 0; `Hold::release` or dropping the `Hold` for all), so a later call's answer can
arrive first as one from the core's threads can on a loaded machine. A held answer is also
released when its sender is dropped, so dropping the hold or the whole script never leaves a
caller waiting. `Hold::waiting` counts only held answers a caller still waits for: a wait that was
dropped (a load a later one superseded, or cancelled) is not counted.

## Consequences
Any new wait inside the bridge's test work must run under `closing` or `abandoned`, or `close`
can hang. Answers must keep going through the channel, not the task's output. The app's own build
carries none of this: `end_own_work` is empty and `run` spawns the work directly.

## Where
- `crates/kchess-ui-app/src/core.rs`: `CoreBridge::hold`, `HeldAnswers`, `CoreBridge::deliver`, `CoreBridge::spawn`, `CoreBridge::run`, `CoreBridge::jittered`, `CoreBridge::held_back`, `CoreBridge::waiting`, `CoreBridge::close`, `CoreBridge::end_own_work`, `Order`, `delayed`
- `crates/kchess-ui-app/src/jitter.rs`: `Jitter`, `Jitter::from_switches`, `longest_delay`, `fresh_seed`
- `apps/gpui/src/e2e/mod.rs`: `Harness::settle`
- `crates/kchess-ui-app/src/scripted.rs`: `Script::hold`, `Hold`, `Hold::waiting`, `Hold::release_one`
