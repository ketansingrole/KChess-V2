# 0029. A castling right whose king or rook leaves the standard start is unticked

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Chess960 allows castling from other squares, so a king moved off e1 could still castle Chess960-style from d1. In the editor, Chess960 castling is ticked on purpose, or comes with a pasted FEN.

## Decision
When a piece is placed, moved or removed (`put_piece`, through `set_board`), each castling right whose king and rook files changed and are not the standard start's is unticked.

## Consequences
A pasted Chess960 position keeps its castling; editing pieces never ticks or keeps a Chess960 right by accident.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::put_piece`
