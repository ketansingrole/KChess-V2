# 0565. The moves between an export and the TV position are found by a bounded search that offers one line or none

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's export of an ongoing game leaves out its last three plies, while its TV feed shows the
position now (ADR 0260). The moves between them can often be recovered: from the exported
position, search every line of exactly that many plies for the one reaching the feed's position
(its pieces, side to move, and its pockets and remaining checks where the feed has them).

Several lines can reach one position: two quiet moves of one side played in either order. The
half-move clock tells them apart when one of them resets it (a pawn move or a capture). In
Crazyhouse the clock after a drop is Lichess's own, so it cannot be trusted there.

Three plies of a middlegame visit about 30 000 positions; a Crazyhouse game with full pockets
visits far more. A move changes at most four squares (castling), so a position differing from
the target on more than four squares per remaining ply cannot reach it; in Atomic an explosion
empties up to nine squares, so that bound does not hold. shakmaty's Antichess
`is_variant_end` ends the game when either side has no pieces; Antichess ends only when the side
to move has none.

## Decision
- `line_between` returns the one line of exactly `plies` moves that reaches the position. When
  more than one does, the half-move clock picks the single one it matches, except in Crazyhouse
  (`half_move_clock_is_trusted`), where several lines give none. No line, or more than one, gives
  None: a wrong move is worse than none.
- The search gives up after `BUDGET` (400 000) positions, or once more than `MOST_LINES` (16)
  lines reach the position, more than the clock could tell apart.
- A branch is cut once the squares changed from the target exceed
  `MOST_SQUARES_ONE_MOVE_CHANGES` (4) per remaining ply, except in Atomic
  (`Search::moves_change_few_squares`).
- `ended` stops a line in Antichess only when the side to move has no pieces, and otherwise as
  the variant says.

## Consequences
A watched game's move list need not wait for three more moves to be played, but a game whose
missing plies could come in either order, or whose search runs over budget, stays behind until
the export catches up. Raising `BUDGET` costs time on every TV update; dropping the Atomic
exception would lose lines with explosions.

## Where
- `crates/kchess-domain/src/between.rs`: `line_between`, `half_move_clock_is_trusted`, `BUDGET`,
  `MOST_LINES`, `MOST_SQUARES_ONE_MOVE_CHANGES`, `Search::visit`, `ended`
- `crates/kchess-core-lichess/src/lichess/watch/feed.rs`: `tv_moves`
