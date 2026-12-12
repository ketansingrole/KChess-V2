# 0669. A game's result is one type written as its PGN string, so fields that were strings read and write as before

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A game's result crossed the core boundary and was stored in documents as a string: `1-0`, `0-1`,
`1/2-1/2`, or `*` when the game goes on, was abandoned or its result is not known. Some fields
were a string left empty while no result is known. The PGN reader accepted the en and em dashes
typesetting puts in a result as the hyphen, and read anything else (`½-½`, a result with spaces)
as no result.

## Decision
- `GameResult` is the one type for a result. It is written as its PGN string, so every field that
  was a string reads and writes exactly as before.
- `GameResult::parse` accepts what the PGN reader accepted before the type: the hyphen, en dash
  or em dash in each result, and nothing else.
- `empty_as_none` writes an optional result as its string and no result as the empty string,
  for the fields that have always been a string empty while unknown.

## Consequences
Changing a result's written form, or what `GameResult::parse` reads, changes stored documents and
the wire, and must be a migration. The test `parse_reads_what_a_pgn_writes` holds what is read.

## Where
- `crates/kchess-domain/src/result.rs`: `GameResult`, `GameResult::parse`, `empty_as_none`, test
  `parse_reads_what_a_pgn_writes`
- `crates/kchess-domain/src/online_game/model.rs`
