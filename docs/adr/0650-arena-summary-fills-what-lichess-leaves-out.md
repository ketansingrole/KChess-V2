# 0650. An arena's summary fills in what Lichess leaves out: its status from Lichess's numbers, a whole FEN for its featured game, its end from its start and length

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's arena list gives an arena's `status` as a number: 10 created, 20 started, 30 finished.
The featured game of an arena's extras carries a FEN of the board and the side to move only.
An arena on its own (`GET /api/tournament/{id}`, and the answer to creating or editing one) sends
its start and its length in minutes, not its end, and may leave out `rated`. Without an end, a
joined arena was kept a day, and engine help stayed locked that long once it ended unseen
(2026-12-03).

## Decision
- `arena_status` reads 20 as started and 30 as finished; any other number, 10 included, is
  created.
- `fen_from_board_and_turn` keeps the first two fields Lichess sends and completes them with no
  castling, no en passant square and move counters `0 1`.
- `arena_detail_summary` computes `finishes_at` as its start plus its minutes, only when both are
  known and positive; an arena without them has no end.
- An arena is rated unless Lichess says `rated: false`.

## Consequences
The memberships kept until `finishesAt`
([0445](0445-tournament-memberships-newest-change-wins.md)) and the engine-help lock
([0129](0129-online-engine-help-held-until-checked.md)) rely on an arena's detail having an end.
A FEN of the featured game cannot be used to know castling rights or the move number.

## Where
- `crates/kchess-core-lichess/src/lichess/tournaments/arena.rs`: `arena_status`,
  `fen_from_board_and_turn`, `arena_extras`, `arena_detail_summary`
