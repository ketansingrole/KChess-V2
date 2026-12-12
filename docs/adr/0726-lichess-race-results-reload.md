# 0726. A running Lichess race's results are read again a second after it ends

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A race opened from a lichess.org/racer link may still be running. The standings Lichess returns
while it runs are those of the moment, and once stayed as the race's result. Lichess has the last
scores only a little after the race's end.

## Decision
When the results read show a race still running by this computer's clock, the page schedules
another read for one second past the race's end (`LICHESS_LAST_SCORES_DELAY_MS`), and shows the
final scores from that read.

## Consequences
A change to the race page must keep the second read; showing only the first read leaves the
standings of the moment as the result.

## Where
- `crates/kchess-page-puzzles/src/race.rs`: `RaceResults::load`, `until_finish`,
  `LICHESS_LAST_SCORES_DELAY_MS`
