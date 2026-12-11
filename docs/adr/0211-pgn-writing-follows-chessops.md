# 0211. PGN is written as chessops writes it, with variant names other PGN readers know

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
PGN that KChess writes is compared with what Lichess sends (a study against its download), read
back by KChess, and opened by other chess programs. chessops' `makePgn` writes move text as tokens
joined by single spaces. Other PGN readers know variants by the names in the PGN `Variant`
header (`King of the Hill`), not by Lichess's keys (`kingOfTheHill`).

## Decision
`make_pgn` writes headers, comments, NAGs and variations as `makePgn` does, building the move
text token by token (`Tokens`) as `tokens.join(' ')` would. `setup_pgn` names a variant by its
`Variant::label`, and adds `SetUp` and `FEN` when the start is not the standard one or the
variant is Chess960.

## Consequences
A change to the writer must keep its output byte for byte, or a study unchanged since its
download reads as changed. The test `setup_pgns_name_their_variant_as_pgn_readers_know_it` holds
the variant names.

## Where
- `crates/kchess-domain/src/pgn.rs`: `make_pgn`, `Tokens`, `write_move`, `setup_pgn`
