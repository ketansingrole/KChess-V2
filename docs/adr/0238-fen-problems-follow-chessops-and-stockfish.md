# 0238. A FEN is refused as chessops refuses it, and a standard position with more than 16 pieces a side is refused for Stockfish

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A FEN set up for analysis must be a position Stockfish can take. chessops's
`Chess.fromSetup(parseFen(fen))` refuses a FEN for one reason at a time, checked in a fixed order:
empty board, kings, the side not to move in check, pawns on the first or last rank. The rules
corpus records each refusal by chessops's own code (`empty`, `kings`, `oppositeCheck`,
`pawnsOnBackrank`, ...). shakmaty accepts a standard position with more than 16 pieces for a
side, but Stockfish refuses it and quits rather than analyse it: a queen added to a full set made
it quit with "More than 32 pieces".

shakmaty's `Board::king_of` answers only when a colour has exactly one king, so a king for each
side is the board's two kings.

## Decision
`fen_problem` returns the first problem in chessops's order of checks, and `FenProblem::as_str`
gives chessops's code for it. A FEN shakmaty reads as standard chess is refused only as
`TooManyPieces`, when either side, Black as much as White, has more than 16 pieces. The kings
check is that `king_of` answers for both colours.

## Consequences
The codes are pinned by the rules corpus: renaming one breaks it. Pasted text, the board's
analysis, Lichess lookups and the contract check all refuse a position here, so one with too many
pieces never reaches Stockfish. Allowing more pieces would let Stockfish quit mid-analysis.

The 16-pieces-a-side refusal holds only for standard chess and Chess960, which Stockfish plays. A
variant's position (Horde's thirty-six pawns among them) is checked by the variant's rules and
passes, since Fairy-Stockfish plays it.

## Where
- `crates/kchess-domain/src/position.rs`: `FenProblem`, `fen_problem`, `explains_unplayable_fens`
- `crates/kchess-domain/tests/corpus/rules.rs`
- `crates/kchess-contracts/src/check.rs`: `engine_position` (refuses `TooManyPieces` with
  `said::CHECK_EACH_SIDE_CAN_HAVE_AT_MOST_16_PIECES`, since Stockfish quits rather than search it)
- `crates/kchess-contracts/src/check/engine.rs`: `BestMoveOptions` and `AnalysisRequest`
  (`TryFrom<Value>`), `the_engine_is_not_given_positions_stockfish_refuses` (Black's seventeenth
  piece is the queen that made Stockfish quit with "More than 32 pieces"; a Horde start is accepted)
