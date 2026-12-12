# 0578. The puzzles' wire types carry meanings, units and Lichess's behaviour their names do not show

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The puzzle contract types (`crates/kchess-contracts/src/types/puzzles.rs`) cross the wire between
the core and every frontend, and some mirror what Lichess sends, so their field names cannot
change. Many fields carry a unit, an order, an absent-or-null distinction, a counting rule of the
local attempt log (ADR 0474, ADR 0564) or a Lichess behaviour that name and type do not show, and
the core and the Puzzles page rely on it.

## Decision
The core fills the types with these meanings, and frontends rely on them.

Lichess training
- `PuzzleRequest.account` is the connected account to train as; empty trains anonymously, with no
  rating and nothing recorded on Lichess. `angle` is a puzzle theme key (`mateIn2`, `fork`, ...)
  or `mix`.
- `PuzzleDraw.puzzle` is absent when Lichess has no puzzle left for the theme and difficulty;
  `PuzzleDraw.glicko` is the account's puzzle rating when Lichess reports it.
- `PuzzleSolveRequest.rated`: a rated result changes the Lichess puzzle rating; an unrated one
  only marks the puzzle as seen (ADR 0111).
- `PuzzleSolveResult.rating_diff` is the rating change Lichess applied: absent for an unrated
  result, null when Lichess sent none for a rated one (`present_or_null`).
- `PuzzleActivityEntry.date` is when the puzzle was played, in milliseconds since 1970; null when
  Lichess did not say.
- `PuzzleReplay` holds the puzzles of a theme the account failed on Lichess in the last `days` and
  has not solved since. `theme` is the theme's or opening's key (`mix` for every theme), `name` is
  its name as Lichess gives it (the key when Lichess gives none), and `remaining` lists the
  puzzles' ids, the next to play first.
- `PuzzleRace.owner` is who started the race, `players` are sorted best score first, `puzzles` is
  how many puzzles the race had, and `starts_at` and `finishes_at` are milliseconds since 1970.
  `RacePlayer.user` means signed in on Lichess, so the profile can be opened; anonymous racers have
  a made-up name.

The local attempt log
- `PuzzleWrongMove` is a move the player tried first at one of their moves instead of the
  solution's; `index` is the index in the solution of the move it was played instead of.
- `PuzzleAttemptInput` is an attempt as the board saw it at its first verdict, for `puzzles.db`.
  `retry` marks an attempt tried again from the history: kept in the log, left out of the totals
  and the day streak. `revealed` means the solution was shown, `hinted` that a hint was asked for
  before the verdict. `found` and `wrong` count player moves right and wrong at the first try, of
  `total` in the solution. `day` is the local calendar day (`YYYY-MM-DD`). `wrong_moves` is what
  was played at each wrong first try.
- `PuzzleAttempt.at` is when it was played, in milliseconds since 1970. `found` is all of `total`
  for a solve; `wrong_moves` is absent when the log did not keep it.
- `PuzzleTotals` counts attempts by outcome; `moves_tried` is the moves found plus each ending
  wrong move.
- `PuzzleProgress` lists retries but does not count them. `recent` is newest first. `day_streak`
  is the consecutive local days with a solve, ending today, or yesterday until today has one.
- `PuzzleCard` is a puzzle missed at least once and its spaced-repetition card from its attempts
  in order; `puzzle` is as its latest attempt kept it.
- `PuzzleProgressQuery.today` names the local day that is today, and `limit` how many recent
  attempts to list.

The puzzle database
- `PuzzleDbProgress` is streamed to the windows while a download or import runs, and once it
  ends. `received` and `total` are compressed bytes, `total` absent when the server did not say;
  `kept` counts puzzles kept so far; `message` says why it failed. `PuzzleDbPhase::is_terminal`
  marks the last report of a download: none follows it (ADR 0358).
- `PuzzleDbStatus.bytes` is the approximate size on disk; `busy` is true while a download runs,
  whose progress arrives as events.
- `LocalPuzzleQuery.theme` is a theme or, as Lichess's puzzle angles allow, an opening key.

## Consequences
A change to the code that fills or reads these types keeps each meaning, or changes every reader
in the same change. Dropping the absent-or-null distinction of `rating_diff` would show an unrated
result as a rated one Lichess did not score; counting retries would let replaying the history
lengthen a streak.

## Where
- `crates/kchess-contracts/src/types/puzzles.rs`: `PuzzleSolveResult`, `PuzzleAttemptInput`, `PuzzleProgress`, `PuzzleDbProgress`, `PuzzleRace`
- `crates/kchess-core-lichess/src/lichess/puzzles.rs`: `puzzle_next`, `puzzle_solve`, `puzzle_activity`, `puzzle_replay`, `puzzle_race`
- `crates/kchess-core/src/puzzles/attempts.rs`
- `crates/kchess-core/src/puzzles/queries.rs`: `read_status`
- `crates/kchess-core/src/puzzles/mod.rs`
