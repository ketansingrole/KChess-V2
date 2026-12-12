# 0706. Local run scores stay on this computer, kept as earlier builds wrote them

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Storm, Streak, Rush and the practice drills keep their scores in the profile's `runs` table. Each
row carries a `detail`, a JSON object of the numbers, words and flags shown with the score. Rows
written by earlier builds stay in profiles, and a row whose detail cannot be read must not cost
the player the rest of their scores.

## Decision
- The scores are local: nothing in the core sends the `runs` table anywhere.
- `save_run` writes the detail as earlier builds did: its keys in the order sent, whole numbers
  without a fraction (`{"moves":30,"accuracy":87.5,...}`). It answers `isBest` when the score is
  above zero and beats every earlier score of its variant.
- `run_summary` lists the best score per variant (dated by the earliest run that reached it), the
  20 most recent runs and the total. A detail that is not a JSON object reads as an empty one,
  logged at debug level, and a value in it that is not a number, word or flag is left out, so one
  bad row never fails the summary.
- `run_schedule` holds the drills of a kind missed at least once (a run that scored nothing),
  each with the card its runs leave in order, the one due soonest first.

## Consequences
Changing how a detail is written changes rows that earlier builds read back; the test
`a_saved_run_is_stored_as_before` holds the format. Sending scores anywhere would break the
promise that they stay here. A stricter read of the detail would hide a player's runs over one
malformed row.

## Where
- `crates/kchess-core-store/src/store/runs.rs`: `run_summary`, `save_run`, `run_schedule`,
  `clear_runs`, `RECENT_RUNS_LISTED`, test `a_saved_run_is_stored_as_before`
- `crates/kchess-core/src/facade/puzzles.rs`
