# 0338. Lichess's watch feeds are decoded without panicking, keeping only the shapes Lichess sends

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The TV feed, a game's stream, the game export and broadcast PGN are outside input, sent by
Lichess or by whoever runs a broadcast, and what they hold ends up on the board, in the move list
and in the players' names. Some of it follows Lichess's own client: a player with no name and an
`aiLevel` of 0 has no level and shows as "Anonymous", as Lichess's `aiLevel ? ... : 'Anonymous'`
does. In a game export a key sent as `null` is not an absent key.

## Decision
- `feed.rs` denies `clippy::indexing_slicing` outside tests, so no index into feed data can
  panic.
- A feed player (`RawPlayer`) may leave out any field or send it as null, but a field of another
  shape makes the player unreadable, shown as `?`. The user's `id` is read only to check its
  shape and is not kept.
- An AI player with no name is "Stockfish level N" for a non-zero `aiLevel`, else "Anonymous".
- A game's details (`parse_game_details`) keep each field of the right type; an unreadable clock
  or speed drops them all.
- A game export (`RawTvGame`) reads each present key strictly (`present`): `null` makes the
  export malformed, and a malformed export keeps its details and gets no moves. `TvGame::setup`
  is absent for a variant KChess cannot replay.
- Positions and moves the feed sends are kept only in the forms the board knows: `display_fen`
  keeps eight ranks of known squares, a side to move, castling and en passant of valid form,
  drops Crazyhouse pockets and promoted-piece marks, and sets the counters to `0 1`;
  `uci_or_none` keeps UCI moves and drops (`P@e4`) and nothing else.
- A broadcast game's id is the eight-character Lichess id ending its `ChapterURL`, else its
  `GameURL`, else its players and board joined.

## Consequences
A malformed field costs the record it is in, or the details of a game, never the whole feed and
never a panic. Loosening a reader to accept another shape must keep the board fed only positions
and moves of the checked forms.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/feed.rs`: `RawUser`, `RawPlayer`, `player_of`,
  `parse_game_details`, `RawTvGame`, `parse_tv_game`, `TvGame`, `display_fen`, `uci_or_none`,
  `broadcast_game`, `last_path_id`
