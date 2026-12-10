# 0305. Standard chess Insights leave out the games Lichess files under a variant

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess files a variant game under the variant's name in its `perf`. Without a filter on
`perf`, a report for standard chess would mix the results and openings of variant games into
its own.

## Decision
A report for a variant reads only games whose `perf` is that variant. A report for standard
chess, the default, leaves out every game whose `perf` is one of the other `VARIANTS`.

## Consequences
A new variant added to `VARIANTS` is left out of standard reports at once. A source of games
that does not set `perf` to the variant's key for a variant game would have that game counted
as standard.

## Where
- `crates/kchess-core-store/src/store/insights.rs`: `clauses`
