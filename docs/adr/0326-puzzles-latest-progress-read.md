# 0326. Puzzles keeps only the latest progress read or recorded attempt

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Puzzles page reads the attempt log's progress as it is shown, and every attempt it records
answers with the progress whole. The core answers these in any order: a progress read started
before a solve, arriving after the solve's answer, took the solve back out of the latest attempts.

## Decision
A progress read and a recorded attempt each start a turn of one epoch
(`PuzzlesPage::progress_reads`, a `crate::loading::Epoch`). An answer replaces `progress` only
while its turn is still the current one.

The History tab holds its own epoch for the same reason (`PuzzleHistory::progress_reads`): each
time the tab is shown it reads the progress, the core answers those reads in any order, and a read
from before a puzzle was played, arriving last, left that puzzle out of the history.

## Consequences
A new read or write that answers with the progress must start a turn and check `is_current`
before it writes `progress`; one that writes without it can show the log from before a solve.

## Where
- `crates/kchess-page-puzzles/src/lib.rs`: `PuzzlesPage::progress_reads`, `PuzzlesPage::shown`
- `crates/kchess-page-puzzles/src/train.rs`: `PuzzlesPage::record`
- `crates/kchess-page-puzzles/src/history.rs`: `PuzzleHistory::progress_reads`, `PuzzleHistory::shown`
