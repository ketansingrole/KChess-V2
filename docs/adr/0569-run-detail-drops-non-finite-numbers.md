# 0569. A run's detail drops a number that is not finite before it is saved

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A finished run is saved with its detail: the numbers, words and flags shown with its score (an
accuracy, the side played). The core refuses a run whose detail holds a number that is not finite
(`RunInput`'s check asks for "a finite number"), so one NaN would refuse the whole run and
lose its score.

## Decision
`runs::input` leaves out of the detail any number that is not finite, and keeps the rest in the
order given. The run is saved without that value rather than refused.

## Consequences
A page that reads a detail number back (`runs::number`) must treat it as possibly missing. A new
check the core adds on detail values should be met the same way in `runs::input`, or a run can be
refused for one bad value.

## Where
- `crates/kchess-ui-app/src/runs.rs`: `input`, `number`
- `crates/kchess-contracts/src/check/puzzles.rs`: `RunInput`
