# 0392. A puzzle starts on the player's move, its solution alternates from there, and any mate solves it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's puzzle API answers in two shapes. Current answers carry the starting `fen` and the
opponent's `lastMove` that led to it. Older answers carry only the source game's PGN and an
`initialPly`: the first `initialPly + 1` moves of the game lead to the puzzle. That count was read
with JavaScript's `Number(…)`, so an absent `initialPly` is NaN and slices no moves, and a null one
is 0. A solution is a list of UCI moves alternating player, opponent, player, ending with the
player's move. On Lichess any move that checkmates is accepted, not only the scripted one.
Practice drills reuse the same shape for mistakes from variant games (Crazyhouse drops such as
`P@d4`), while every Lichess puzzle is standard chess, and states stored before drills existed
have no variant field. UCI may write castling as the king taking its own rook (`e1h1`).

In Lichess's puzzle file, a row's `Moves` starts with the opponent's move, played from the row's
`FEN`; the rest is the solution.

## Decision
- `from_api` takes `fen` and `lastMove` when both are present and non-empty; otherwise it replays
  the game's SAN moves up to `initialPly + 1` (by `js::to_number` and `js_slice_end`) and refuses
  the puzzle when one of them is illegal or the solution is empty.
- `Puzzle::fen` is the position with the player to move; `Puzzle::last_move` is the opponent's
  move that led there, shown as the board's highlight.
- `player_move` answers only at an even `PuzzleState::index` (the player's moves); at an odd one
  the opponent's scripted reply is due, and typing it is no answer. The solution's move or any
  other checkmating move is right; the puzzle is solved after the last solution move or a mate.
- `Puzzle::variant` and `PuzzleState::variant` are skipped when standard, so a standard puzzle
  serializes as before drills existed; a drill's moves are played by its variant's rules
  (`position_of`), and a drop highlights the square it lands on (`drill_squares`).
- `squares_for` highlights castling as the king's two-square step (`e1g1`), even when the UCI
  writes the king taking its rook; only that detection needs the position, so an unreadable FEN
  still highlights the move's own squares (`move_squares`).
- `puzzle_from_db` plays a stored row's first move from its FEN to give `Puzzle::fen` and
  `Puzzle::last_move`, keeps the rest as the solution, and drops a row the rules cannot play or
  whose solution is empty; `write_sample` does not store such rows.

## Consequences
A change to the solution's parity, or to accepting alternative mates, changes which answers count
as right compared with Lichess. Serializing the variant for standard puzzles changes stored and
wire states. Dropping the PGN fallback refuses older answers.

## Where
- `crates/kchess-domain/src/training/puzzle.rs`: `Puzzle`, `PuzzleState`, `from_api`,
  `player_move`, `opponent_reply`, `squares_for`, `castling_side`, `drill_squares`, `move_squares`
- `crates/kchess-core/src/puzzles/queries.rs`: `puzzle_from_db`, `write_sample`
- `apps/cli/src/puzzle.rs`: `Solving`, `Solving::answer`
