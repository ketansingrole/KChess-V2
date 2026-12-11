# 0493. Puzzle history shows its loading line until the first progress answer, and drops Lichess activity once no account is shown

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Puzzles → History lists the attempts kept on this computer, from the core's `puzzleProgress`,
beside what Lichess recorded for the rated account, from `puzzleActivity`. Drawn before the
progress had answered, the list said "No puzzles yet", and the totals arriving afterwards pushed
it down. Lichess activity is loaded per account; a load started for the previous account can
still be on its way after the tab is shown with no account at all.

## Decision
`PuzzleHistory::progress_known` stays false until the core has answered a progress read once,
whether with progress or a failure; until then the page draws only its loading line. When
`PuzzleHistory::load_activity` runs with no account, it stops the activity load under way, so an
answer for the previous account never lands.

## Consequences
The page never shows an empty list or totals before the first answer, at the cost of a loading
line on every first show. A change that loads activity without an account, or that drops the stop,
can show one account's Lichess history under no account.

## Where
- `crates/kchess-page-puzzles/src/history.rs`: `PuzzleHistory::progress_known`, `PuzzleHistory::shown`, `PuzzleHistory::load_activity`
