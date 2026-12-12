# 0508. A game's board is worked out once per change of its moves, and a saved game resumes from its last legal move

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A page drawing a game needs its position, each move in SAN, how it ended and any draw by
repetition or the fifty-move rule. Replaying the moves on every draw would repeat that work. A
saved game can hold a move the rules refuse: kept but never played, it made every later move
refused too, so the game could not go on.

## Decision
- `Board` replays a setup and its moves once, when they change, and keeps the position, SANs,
  draw and end.
- `Board::new` keeps moves past the first illegal one but does not play them; `Board::sans` lists
  only the moves played. An illegal setup is refused.
- `Board::playable` drops the first illegal move and every one after it. `ComputerGame::resume`
  and `LocalGame::resume` read saved games through it, so they go on from their last legal move.

A game page draws its position from its `Board`: `board_position_at` takes the board's own
position at the latest move and beyond, so drawing the game as it stands replays nothing; only an
earlier ply is replayed (`position_at`). The test `a_boards_moves_and_positions_are_its_replays`
holds that the board's SANs and positions equal a fresh replay at every ply, past an illegal move
and in a variant.

## Consequences
A page reads the board rather than replaying. A new way to read a saved game must go through
`Board::playable`, or a stored illegal move blocks the game again. The test
`a_saved_game_goes_on_from_its_last_legal_move` holds the failure.

## Where
- `crates/kchess-domain/src/games.rs`: `Board`, `Board::new`, `Board::playable`, `Board::sans`
- `crates/kchess-domain/src/games/computer.rs`: `ComputerGame::resume`, test `a_saved_game_goes_on_from_its_last_legal_move`
- `crates/kchess-domain/src/games/local.rs`: `LocalGame::resume`
- `crates/kchess-ui-board/src/game/view.rs`: `board_position_at`, test `a_boards_moves_and_positions_are_its_replays`
