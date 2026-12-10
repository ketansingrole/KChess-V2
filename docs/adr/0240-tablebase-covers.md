# 0240. A tablebase covers a position with at most its pieces and no castling rights, asked in one place

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess's tablebase covers positions of up to seven pieces. No tablebase holds a position with
castling rights left, in any variant's position alike. Lichess's tablebase, the tables on this
computer and the command line's `explore` each need to know whether a position is covered before
asking.

## Decision
`LICHESS_TABLEBASE_PIECES` is 7. `tablebase_covers` answers whether a position has no more pieces
than a tablebase's tables hold and no castling rights; every caller asks it rather than counting
pieces itself.

## Consequences
A change to what a tablebase covers is made once, in `tablebase_covers`. If Lichess's tablebase
grows, `LICHESS_TABLEBASE_PIECES` must follow it, or KChess will not ask it about positions it
could answer.

## Where
- `crates/kchess-domain/src/position.rs`: `LICHESS_TABLEBASE_PIECES`, `tablebase_covers`
- `crates/kchess-core-lichess/src/lichess/lookups.rs`
- `crates/kchess-core-store/src/tablebase/mod.rs`
- `apps/cli/src/main.rs`: `explore_request`
