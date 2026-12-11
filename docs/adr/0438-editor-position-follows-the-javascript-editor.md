# 0438. The board editor's position is edited as the JavaScript editor edited it and written with X-FEN castling

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The board editor's position rules were ported from the earlier JavaScript editor, and the voice
corpus (`crates/kchess-domain/tests/corpus/voice.rs`) pins their answers, odd inputs included. In
JavaScript a square name's rank picks a board row by array index: anything but an integer within
`0..len` reads as undefined. Writing past the end of a row's array leaves holes, which `join`
writes as nothing. A FEN pasted from a Lichess link has `_` between its fields. A Chess960 FEN may
name castling rooks by file, as Shredder-FEN and X-FEN do (`HAha`), and engines and Lichess read
X-FEN's `KQkq`, which name the outermost rook on each side.

## Decision
- `at_index` keeps JavaScript's array-index rule; `with_piece` refuses with `NoSuchBoardRow` where
  JavaScript would have read undefined, and a piece put on a file past the row's end is written
  straight after the row's last square, with no empty squares between, as `join` wrote it.
- `castling_available` uses the Chess960 rule, which includes the standard one: the king on its
  back rank from b to g, and a rook on that rank on the side castled to.
- `EditorSetup::from_fen` splits fields as `fen_setup` read them (`split_fen`, so `_` too), ticks a
  rook-file letter as the side its rook stands on (`castling_letters`: right of the king is short,
  anything else long), and keeps an en passant square only on the third or sixth rank. It relies
  on `fen_setup` having already accepted the field, so it is `-` or a square.
- `EditorSetup::fen` writes castling rights as `KQkq`, and both those rights and the en passant
  square only where the pieces allow them (`castling_available`, `en_passant_squares`); a ticked
  right or a chosen square the pieces do not allow is left out of the FEN, not refused.

## Consequences
A change must keep the corpus answers byte for byte. A Chess960 position pasted in keeps its
castling but is written back in X-FEN, never Shredder-FEN. Ticked state and what the FEN says can
differ, so callers show `castling_available` and `en_passant_squares` beside the ticks.

## Where
- `crates/kchess-domain/src/editor.rs`: `at_index`, `with_piece`, `castling_available`,
  `en_passant_squares`, `castling_letters`, `EditorSetup::from_fen`, `EditorSetup::fen`
- `crates/kchess-domain/src/rules.rs`: `split_fen`
