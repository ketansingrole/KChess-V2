# 0049. Insights breaks results down by time of day in four-hour blocks, not by hour

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The report gives a record per hour of the day; drawn as 24 rows, they are thin and hard to read.

## Decision
`by_time` sums the hours into six four-hour blocks (`00:00–04:00` and so on).

## Consequences
The by-time breakdown has six rows; a finer one would need another way to draw it.

## Where
- `crates/kchess-page-insights/src/figures.rs`: `by_time`
