# 0210. PGN is read as chessops reads it, by a hand-written lexer that cannot panic and holds one bounded game at a time

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
PGN is outside input: files, downloads, pasted text and studies from Lichess, of any size and
from any program, some damaged or hostile. KChess reads it as chessops (the PGN library Lichess
uses) does, so a game reads the same in KChess as on Lichess. chessops reads move text with two
regular expressions, one for a header and one for a move-text token. Older PGN files are written
in Latin-1, not UTF-8. chessops drops a `;` comment as it reads it, so editing another move of a
study and saving it lost that comment (2026-11-24).

## Decision
- The parser denies `clippy::indexing_slicing` outside tests, so no slice index can panic on
  input. The one exception is a node id, through `Game::node` and `Game::node_mut`: ids come only
  from the game itself (node 0 is the start, `Game::add_move` returns the rest) and nodes are
  never removed, so an id always indexes `Game::nodes`. The open variations are a `Frames` whose
  root frame is held apart from the stack, so there is always a current frame and `Frames::pop`
  cannot remove it, and no caller needs an `expect`.
- `match_header`, `next_token` and `match_san` are hand-written equivalents of chessops' two
  patterns, trying optional parts in the regex's backtracking order; the test
  `lexer_agrees_with_the_chessops_patterns` checks them against the patterns themselves
  (`header_regex`, `token_regex`, with `regex` only a dev-dependency). Each header and each
  token must consume part of the line, or reading stops rather than looping.
- A move's text is a `San`: lexed tokens are at most ten bytes and stay inline, so parsing
  allocates nothing per move; text supplied whole (a SAN list to write out) may be longer and
  goes on the heap.
- Unlike chessops, a `;` comment is kept as the move's comment, as a brace comment is, and
  written back in braces (`a_semicolon_comment_is_kept_as_the_moves_comment`).
- `PgnReader` reads a stream of any size one game at a time, holding only the game being read.
  A line that is not UTF-8 is read as Latin-1. A game longer than `MAX_GAME_BYTES` (4 MiB; the
  value was chosen, not measured) is skipped whole up to the next game's headers (a `[` after a
  blank line) and reported as `PgnItem::TooLarge`, and a single line is never held past that
  size.

## Consequences
A change to the lexer must keep the reference test passing, or KChess and Lichess read the same
PGN differently. New parser code must index through `get` or through `Game::node`, and nodes must
never be removed from a `Game`. A game over 4 MiB, however legitimate, cannot be imported.

## Where
- `crates/kchess-domain/src/pgn.rs`: `San`, `Game::node`, `Game::node_mut`, `Frames`, `match_header`, `match_san`, `next_token`, `tokens`, `Parser::handle_line`, `Parser::read_moves_until_comment`, `MAX_GAME_BYTES`, `PgnItem`, `PgnReader`
