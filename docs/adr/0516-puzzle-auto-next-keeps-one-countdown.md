# 0516. Train's automatic next puzzle keeps one countdown and moves on only from its own puzzle

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
With the automatic next puzzle on (`puzzle_auto_next`), each solve on the Train tab starts a
countdown (`AUTO_NEXT_DELAY`) held in the page's `timers`. The page lives as long as the app: a
countdown pushed per solve and never dropped kept one task for every puzzle solved since the page
opened. By the time a countdown ends, the player may already have moved on by hand or changed what
to train, which replaced the puzzle it was started for.

## Decision
- `PuzzlesPage::done` clears `timers` before pushing a new countdown: an earlier puzzle's
  countdown has nothing left to do once its puzzle was replaced.
- The countdown remembers the session's `puzzle_key` when it starts, and goes on to the next
  puzzle only if that key is still the session's and the session is `Phase::Ready`.

## Consequences
A countdown that skipped the key check would skip a puzzle the player just chose. Pushing without
clearing grows `timers` by one task per solve for the page's life.

## Where
- `crates/kchess-page-puzzles/src/train.rs`: `PuzzlesPage::done`
- `crates/kchess-page-puzzles/src/lib.rs`: `PuzzlesPage::timers`
