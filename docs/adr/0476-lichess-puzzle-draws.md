# 0476. A Lichess puzzle draw takes a batch and shows one not drawn recently; running out is empty

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess serves an account its next unplayed puzzles until a result reaches it, so a puzzle left
with Next, or drawn again before its result arrived, would come back first. Lichess picks an
account's puzzles near its rating plus the difficulty's offset (Harder is +300) and skips puzzles
the account has played, so a narrow theme such as one opening can run out at one difficulty while
others still have puzzles. Lichess answers running out with an empty batch, or a 404 from the
anonymous `/api/puzzle/next`. `/api/puzzle/replay` also answers a 404 when no failed puzzle of the
theme is left to replay.

## Decision
- With an account, `puzzle_next` asks `/api/puzzle/batch/{angle}` for `DRAW_BATCH` puzzles and
  `pick_unseen` shows the first not among the account's last `RECENT_DRAWS` draws, else the one
  drawn longest ago; draws are remembered per account (lower-cased) in `Lichess::drawn_puzzles`.
- An empty batch, or a 404 for the anonymous draw, is a `PuzzleDraw` with no puzzle, not an error.
- A 404 from `puzzle_replay` is a `PuzzleReplay` with nothing remaining.

## Consequences
Asking for a single puzzle per draw would repeat puzzles whose results have not reached Lichess.
The pages must show an empty draw or replay as "none left", not as a failure; a real failure still
comes back as an error.

## Where
- `crates/kchess-core-lichess/src/lichess/puzzles.rs`: `DRAW_BATCH`, `RECENT_DRAWS`, `pick_unseen`, `puzzle_next`, `puzzle_replay`
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::drawn_puzzles`
