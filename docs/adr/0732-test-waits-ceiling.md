# 0732. The tests' shared waits poll every 10 ms and fail after a generous ceiling

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Tests of the Lichess service, the engines and `kchess-core` wait for conditions that arrive from
tasks and processes: an event, an engine's answer, a file. A fixed sleep either slows every run or
fails on a loaded machine, and a test that carries on after a wait that gave up runs in a state it
never reached.

## Decision
`until` and `wait_until` poll their check every 10 ms and fail the test with what it was waiting
for once the time is up. `UNTIL_LIMIT` is 30 seconds: a ceiling for a condition that never comes,
not a pause, so a passing test never waits for it, and generous enough for a loaded Windows runner.

## Consequences
Raising a test's wait to hide a flaky condition is not a fix; a wait that is reached means the
condition never held. A test never continues after `until` has failed.

## Where
- `crates/kchess-core-testkit/src/waits.rs`: `UNTIL_LIMIT`, `until`, `wait_until`
