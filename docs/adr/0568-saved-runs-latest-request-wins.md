# 0568. A page's saved runs keep only the latest read or save's answer

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A page of timed runs (Puzzle Rush, the practice trainers) reads its saved runs when it opens
(`runSummary`), and each save (`saveRun`) answers with the whole summary again, the new run in it.
The core answers these calls in any order. The opening read answered after a save, or one save's
answer after the next save's, once put back a summary without the later run, and with it the
wrong best score and tick.

## Decision
`Records` numbers every read and save on one epoch (`Records::requests`). Only the latest
request's answer replaces the summary shown. A save's `saved` callback (whether the run is a best,
or why it was not saved) is told only while that save is still the latest; a later save's answer
holds the earlier run too, so nothing is lost by dropping the older answer. A summary heard from
elsewhere (a lesson's save told to its course list, `Records::adopt`) invalidates every read and
save in flight. A failed read or save is logged under the page's area and the summary shown stays.

## Consequences
Every new call that answers with a summary of saved runs must start a turn on `requests` and check
it before applying the answer. A page that needs to hear every save's outcome cannot rely on
`saved`: it is skipped when a newer request was sent before the answer.

## Where
- `crates/kchess-ui-app/src/runs.rs`: `Records`, `Records::load`, `Records::save`,
  `Records::adopt`
- `crates/kchess-ui-app/src/loading.rs`: `Epoch`
