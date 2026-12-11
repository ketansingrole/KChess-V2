# 0289. A database's move, line and position encodings depend on nothing a shakmaty upgrade could change

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A game database stores games as encoded main lines and indexes them by position and pawn
structure. The files outlive the release that wrote them, and the next release may bring a newer
shakmaty, whose legal move order, hashing internals or type layouts are not promised to stay the
same.

## Decision
- A main line is one byte a move: the move's index among the position's legal moves in an order
  fixed here (`ordered_moves`, by from square, to square and promotion), never shakmaty's
  generation order. No position has more than 218 legal moves, so a byte holds any index.
  `coded_move` finds the move at an index with a partial selection, not a full sort, since no two
  moves share a place in the order.
- A line whose byte names no legal move is damaged, and reading it gives none rather than a guess.
- A position's key is shakmaty's 64-bit Zobrist hash, which uses Polyglot's keys and which
  shakmaty keeps stable. The en passant square counts only when a capture there is legal, so
  transpositions share a key. A test pins the start position's key to Polyglot's.
- A pawn structure's key (`structure_key`, 32 bits: each side's pawns and its count of knights,
  bishops, rooks and queens) is computed from bitboards (a1 = bit 0) and fixed constants alone.
- A packed move (`pack_move`, 16 bits) is from (6 bits), to (6), promotion role (3) and whether it
  castles (1). Positions castle king-takes-rook (`rules`), so a castle's `to` is its rook's square.

## Consequences
Changing `order_key`, the constants in `structure_key`, the bit layout of `pack_move` or the
hash `position_key` uses makes every existing database unreadable or wrong; such a change needs a
new format and a migration. A shakmaty upgrade that changed Polyglot's keys would fail
`the_start_positions_key_is_polyglots`.

## Where
- `crates/kchess-domain/src/gamedb/mod.rs`: `ordered_moves`, `order_key`, `coded_move`,
  `encode_line`, `walk_line`, `position_key`, `structure_key`, `pack_move`
