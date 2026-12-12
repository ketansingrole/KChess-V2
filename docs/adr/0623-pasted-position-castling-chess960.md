# 0623. A position that castles from unusual squares starts a Chess960 game

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A position pasted or set up in the board editor can keep castling rights for a king or rook off
its usual squares (e1/e8, a- and h-file rooks). An engine reads such castling only with
`UCI_Chess960` on (ADR 0105).

## Decision
`setup_from_fen` makes a game's setup Chess960 when the position can still castle with a king or
rook off its usual squares (`chess960_castling`), and standard otherwise, including when the
pieces moved and no castling right is left.

## Consequences
The board editor's Chess960 positions play as Chess960 from there
(`the_editor_keeps_a_chess960_position`). A change that sends such a position as standard makes
the engine misread its castling.

## Where
- `crates/kchess-ui-board/src/game/mod.rs`: `setup_from_fen`, `chess960_castling`
