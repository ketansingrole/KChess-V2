# 0495. A puzzle run's clock is charged before a move is scored, and a save's answer shows only in its own run

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Storm, Streak and Rush runs keep their clock by ticks: each tick takes the time gone since the
last one off the clock. A move or solve scored against the last tick's clock was scored while time
had already run out, so it still counted, and its combo bonus could put time back and keep the run
going.

Saving a finished run answers later, through the run kind's records (which already keep the
summary the save returns). A save that failed late showed its failure in the next run.

## Decision
`PuzzleRush::on_move` and `PuzzleRush::on_done` first charge the clock (`PuzzleRush::charge`), which
ends the run when time is out; only a run still going scores the move or solve.

Every run starts and ends a turn of `PuzzleRush::generation`; `PuzzleRush::run_saved` shows the
save's result or failure only while the run that saved is still the current turn.

## Consequences
A new way to score in a run must charge the clock first, or a move after time ran out scores and
can revive the run; the test `a_move_after_the_clock_ran_out_ends_the_run` holds this. A new
answer that reaches the run panel must carry the turn it was asked under and check `is_current`.

## Where
- `crates/kchess-page-puzzles/src/rush.rs`: `PuzzleRush::charge`, `PuzzleRush::on_move`,
  `PuzzleRush::on_done`, `PuzzleRush::run_saved`
