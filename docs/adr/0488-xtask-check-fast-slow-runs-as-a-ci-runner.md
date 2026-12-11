# 0488. `check-fast --slow` runs the tests as on a CI runner, on a share of this machine

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
CI's runners have 3 or 4 slow cores; a developer's Mac has 10 or more fast ones. Most tests that
went red only on CI had passed locally first: an event that came after an answer (#487), a wait
that ran out, work that started a thread per core. A race shows in one run of many, not in one.

Tokio's runtimes, the core's among them, start a worker per core unless told otherwise, so a
held process that still reports the machine's cores keeps the local thread count.

Measured on a 10-core M-series Mac, 2026-12-02, with eight processes busy at once: 5.1 s as usual,
12.8 s at the utility quality of service (about a runner's pace), and 37.5 s at background, at
which 71 of 80 runs of one engine test failed on waits a runner never meets. On a loaded runner a
core answer was kept waiting about a frame and a half.

## Decision
`--slow` builds the tests as usual, then runs them held to a runner's share of the machine:

- On macOS under `taskpolicy -c utility` (inherited by every process it starts), not background;
  on Linux under `taskset -c 0,1`, which the tests also see as the machine's core count. Windows
  has no such command, so only the switches below apply there.
- `KCHESS_CORES=2` (a runner's 3 or 4, less one for the tests beside it), with
  `TOKIO_WORKER_THREADS` set to the same count.
- `KCHESS_TEST_JITTER=20`: the app's core answers and events arrive late by a seeded delay of up to
  20 ms (see the core bridge's test delays).
- The tests the branch changed then run `--repeat` times over (10 by default): nextest's stress run
  for the packages it runs, and the app's `cargo test` once per round.

The changed tests are found from `git diff -U0` against the base, the working tree's changes and
new files included: each changed line maps to the `fn` it lies in, or to the `fn` below when the
line is in the attributes or comments above one. For a removal, git places the hunk at the line
before it, so that line counts as changed; a deleted file has none.

## Consequences
Changing the quality of service, the core count or the jitter changes how closely a slow run
matches a runner; re-measure before moving them. A new runtime or thread pool sized by core count
needs its own switch set here.

## Where
- `tooling/xtask/src/slow.rs`: `CORES`, `JITTER`, `command`, `held`, `repeat_commands`
- `tooling/xtask/src/slow.rs`: `changed_tests`, `changed_lines`, `tests_at`
- `tooling/xtask/src/check.rs`: `run_tests_slowly`
- `crates/kchess-ui-app/src/jitter.rs`
