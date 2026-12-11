# 0290. A stored game keeps its kept headers as columns and only what they cannot hold in `extra`

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Most games in a database are plain: the seven-tag roster, ratings, ECO and opening, and a main
line. Others carry other headers, comments, NAGs, clocks and evals, a set-up start, or variations.
Storing every game's PGN text would make the plain ones many times larger than their columns and
move code. Players' names can be merged in a database after a game was imported (`names`).
Lichess writes a game's `UTCDate` with the same value as its `Date`.

## Decision
- The headers in `KEPT_HEADERS` are columns. Empty and unknown (`?`) values are kept as none. The
  result column holds 1 for White, 0 for a draw, -1 for Black and NULL when unknown
  (`GameResult::score`).
- A plain game (only kept headers, no comment, NAG, variation or set-up start) has no `extra` and
  is written again from its columns and moves.
- Otherwise `extra` starts with a byte saying what follows: `EXTRA_NOTES` (1) for the notes
  `notes::pack` wrote, or `EXTRA_TEXT` (2) for the game's full PGN text, used when it has
  variations or the notes cannot hold it exactly. Any other first byte is damaged, and the game
  reads as none.
- A game kept as text is written with the players the database names now, so merged names replace
  the text's.
- A header whose value starts as a column's does (Lichess's `UTCDate`, as its `Date`) is stored as
  sharing that start, so reading it needs the columns (`stored_header`); `header_of` reads the
  rest from `extra` alone. Reading must step past such a header: once it stopped there, and a
  Lichess download's `TimeControl`, and with it every speed search and Insights, was lost.
- Only standard chess is stored; Chess960 counts as standard (`rules::pgn_variant`).

## Consequences
The first byte values of `extra` are part of the file format and only grow. A new kept header
changes which games are plain and needs a migration. Notes take about four bytes a move plus the
headers' text (`a_broadcast_game_is_kept_in_its_notes_exactly` holds them under a quarter of the
PGN text).

## Where
- `crates/kchess-domain/src/gamedb/mod.rs`: `KEPT_HEADERS`, `EXTRA_NOTES`, `EXTRA_TEXT`, `store`,
  `is_plain`, `known`, `pgn_of`, `game_of`, `with_players`, `header_of`, `stored_header`,
  `GameResult::score`
- `crates/kchess-domain/src/gamedb/notes.rs`: `pack`
- `crates/kchess-domain/src/gamedb/notes.rs`: `header`
