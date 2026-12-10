# 0261. Chess rules keep the semantics earlier releases had with chessops, on top of shakmaty

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Earlier releases read and wrote positions and moves with chessops. Stored documents (games,
studies, databases) hold the FENs, UCI moves and SAN those releases wrote, and KChess must read
them back and write them out identically. KChess now generates moves with shakmaty, which is
stricter or looser than chessops in places: it allows a side in check or a pawn in a Racing Kings
position, which chessops refuses, while every other rule chessops checks shakmaty already refuses.
Lichess writes a pawn drop as `P@e4`, older games wrote `@e4`, and engines and Lichess read
Chess960 castling rights in X-FEN letters.

## Decision
`crates/kchess-domain/src/rules.rs` reimplements every observable behaviour of chessops over
shakmaty's move generation:
- `parse_fen` follows chessops' `parseFen`: fields split on runs of whitespace or `_`, lenient
  about missing fields and strict about everything present; `make_fen` and `write_fen` follow
  `makeFen`.
- `setup_position` builds every position in Chess960 castling mode, so castling is represented
  generically as the king taking its own rook (`UciMove`, `dest`, `legal_move` accepts the king's
  destination or the rook's square), and adds `chessops_valid` for the Racing Kings rules
  shakmaty lacks.
- `parse_uci`, `legal_move` and `make_uci` follow `parseUci`, `normalizeMove` and `isLegal`.
- `SanPattern` and `parse_drop_san` match chessops' SAN regexes
  (`^([NBRQK])?([a-h])?([1-8])?[-x]?([a-h][1-8])(?:=?([nbrqkNBRQK]))?[+#]?$` and
  `^([pnbrqkPNBRQK])?@([a-h][1-8])[+#]?$`), trying the longest reading first as the regex's greedy
  matching with backtracking does; `san_without_suffix` writes a pawn drop with its `P`.
- SAN disambiguation and parsing generate only the moves that reach the target square
  (`reaching`), not every legal move, as that is much cheaper on a path every move takes.
- `chess960_fen` writes `KQkq` (X-FEN) castling rights.

## Consequences
A change here must keep accepted FENs, UCI normalization, SAN spelling and suffixes, and FEN
output byte-for-byte as before, or stored documents change; the corpus tests in
`crates/kchess-domain/tests/corpus/rules.rs` hold that. Castling takes the first castling move
each way, which relies on the side to move having one castling king. The cost is a second
implementation of FEN and SAN beside shakmaty's own.

## Where
- `crates/kchess-domain/src/rules.rs`: `parse_fen`, `split_fen`, `write_fen`, `setup_position`,
  `chessops_valid`, `UciMove`, `dest`, `legal_move`, `reaching`, `san_without_suffix`,
  `parse_drop_san`, `SanPattern`, `chess960_fen`
