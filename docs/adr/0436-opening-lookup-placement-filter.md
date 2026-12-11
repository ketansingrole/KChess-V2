# 0436. An opening lookup writes a FEN only for a position placed as a named one

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Naming a game's opening once built a FEN and a repetition key for every move, then scanned
backwards for the last named position. Writing a FEN for every move was most of the lookup's time.

## Decision
`placements` holds a hash of the pieces' placement and the side to move (`placement_hash`) for
every position the named lines start or end in. `opening_at` writes a FEN and looks it up in the
table only for a position whose placement hash is among them. The hash is coarser than the table's
key: it leaves out castling and en passant, so it never turns away a named position.

## Consequences
`placement_hash` must stay coarser than `rules::repetition_key`, and `placements` must hold the hash
of every position `build_table` keys, or named positions lose their names.

## Where
- `crates/kchess-domain/src/training/openings.rs`: `placement_hash`, `placements`, `opening_at`, `build_table`
