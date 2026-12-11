# 0325. The puzzle of the day is checked again whenever Puzzles is shown

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Daily tab keeps the puzzle it fetched. A computer that sleeps through midnight wakes with
yesterday's puzzle on screen, and nothing that ran while it slept moved it on.

## Decision
Each time the Puzzles page is shown, it asks the Daily tab's view, if it is made, to load without
forcing (`DailyPuzzle::load(false, ..)`), which fetches again only when the puzzle shown is from
another day.

## Consequences
Showing the page costs one day comparison, and a fetch only after the day changed. Dropping the
call from `PuzzlesPage::shown` leaves a stale puzzle of the day after sleep.

## Where
- `crates/kchess-page-puzzles/src/lib.rs`: `PuzzlesPage::shown`
- `crates/kchess-page-puzzles/src/daily.rs`: `DailyPuzzle::load`
