# 0679. Pasted or dropped text is read in one place, as a link first, then moves, then a position

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Paste, Quick Pick and the analysis board's import all take text a person pasted or dropped and
must agree on what it is: a Lichess link (a study chapter, a broadcast, a TV channel, a
tournament, a profile, a FIDE player, a puzzle, a puzzle race, a challenge, a game), a Chess.com
game link, numbered moves or a position. Some readers overlap: a study chapter's link and a
challenge's link (a game link with a colour query) would also read as a plain game link.

## Decision
`classify` is the only reader, and each caller says what it can open of its answer (`Pasted`). It
tries, in order: the Lichess links, more specific before less (a study chapter before a game, a
challenge before a game), then a Chess.com game link, then numbered moves, then a FEN.
- A Chess.com game is named by the id its synced game is kept under (`cc-l123`).
- Moves count only when a word starts `1.`, the analysis board can play the PGN
  (`pgn_analysable`) and it has at least one move, with or without headers.
- A position needs a `/` and must be a legal position by `fen_problem`.

## Consequences
A new kind of link goes into `classify` at a place that keeps the more specific reader first;
`tests::pasted_text_is_read_as_what_it_is` checks the order. A caller that read pasted text on its
own would disagree with the others.

## Where
- `crates/kchess-domain/src/pasted.rs`: `Pasted`, `classify`, `movetext`, `tests::pasted_text_is_read_as_what_it_is`
- `apps/gpui/src/links.rs`
- `crates/kchess-page-analysis/src/import.rs`
