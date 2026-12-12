# 0111. Puzzle results are sent to Lichess as Lichess itself scores them

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess decides what a sent puzzle result does. On its own site a hint keeps the result but takes
the attempt off the rating. A practice result sent unrated still marks the puzzle as played, so
the next draw is a new puzzle; a result never sent leaves the puzzle to be drawn again. Practice
puzzles do not need the account's puzzle permission, rated ones do. Replayed mistakes are Lichess's
own puzzles even when the player chose downloaded puzzles. A solution longer than 32 player moves
is not a real puzzle.

## Decision
- A result is rated only in Rated mode without a hint (`counts_for_rating`).
- Rated and practice results are sent at the first verdict, unless the attempt is a retry or
  there is no account (`syncs_to_lichess`); the local tally waits for the attempt to end.
- When Lichess asks for a reconnect, Rated stops at `Phase::Reconnect`; Practice draws again
  without the account, marks the attempt `anonymous` and never reports it.
- While a replay runs, the selection trains the replay's theme, and Offline becomes Practice so
  the results reach Lichess (`effective`); any other selection ends the replay.
- Only a rated result's reply is shown as `last_report`: a practice one has no rating change.
- At most `MAX_TRIES` player moves are scored per attempt.
- A rated result is sent as the attempt ends and Lichess answers a moment later; the Train tab
  shows the answer's line from the end, as sending (`PuzzlesPage::rating_text`), so the answer
  does not arrive under the puzzle and push the session's tally and Reset down.

## Consequences
A change to when or how a result is sent must keep Lichess's counting of played puzzles: dropping
unrated practice results makes Lichess draw the same puzzle again. Anonymous practice attempts
are logged locally but never reach Lichess.

## Where
- `crates/kchess-domain/src/trainer/puzzle_session.rs`: `counts_for_rating`, `syncs_to_lichess`, `effective`, `MAX_TRIES`, `Session::report_begin`, `Session::report_settled`, `Session::load_settled`
- `crates/kchess-page-puzzles/src/train_view.rs`: `PuzzlesPage::rating_text`
