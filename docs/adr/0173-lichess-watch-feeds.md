# 0173. Watching a Lichess TV channel or game asks again when its feed goes quiet

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The spectator reads Lichess's watch feeds, which behave in ways the code cannot show:

- The TV feed (`/api/tv/{channel}/feed`, and `/api/tv/feed` for the featured game, which sends
  the same records) and a game's stream (`/api/stream/game/{id}`) have no keep-alive. They are
  silent while a player thinks, and a new request answers at once with the game as it stands.
  On 2026-12-03 a think past the read's idle deadline ended a watch with "Reconnecting…" and
  nothing reconnected: a simul's host going round his boards leaves each game quiet for long.
- A reconnected TV feed sends its featured game again, as a `featured` record for a game
  already shown.
- Lichess closes a game's stream once the game is over.
- A game stream's description carries the starting position as `initialFen`, not `fen`, and is
  sent first and again as the game ends.
- The game export (`/api/games/export/_ids`) answers PGN unless the request asks for NDJSON,
  one line per game.
- A broadcast PGN feed ends every game with two blank lines.

## Decision
- `follow_tv` and `follow_game` take a `Followed::Stalled` read of a session still current as a
  cue to ask again, not as a failure; every other end goes to `Followed::ended`.
- A `featured` record for the game already shown goes on with it (`Featured::go_on`): its moves,
  details and line-up are kept, and only a game with another id replaces it.
- A game stream that ends with its game finished is reported as `WatchPhase::Ended` with no
  message; one that ends otherwise offers a retry.
- A description with no `fen` shows the position the stream already reached for that game, or
  else its `initialFen`, or else the standard start; the description sent again at the end keeps
  the position reached.
- One game is fetched from the export with `Accept: application/x-ndjson`, outside the bulk
  export lane, so it does not wait behind bulk downloads.
- A record that does not parse as JSON ends the feed as it arrives.
- `take_pgn_games` splits the broadcast text at `"\n\n\n"` and keeps the last part until more
  arrives or the feed ends.

## Consequences
A change to the stream reader's idle deadline or to `Followed` must keep the TV feed and a
watched game reconnecting on silence. A watched game that ends shows no retry. The featured
game's move list survives a reconnect.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/spectator.rs`: `Inner::follow_tv`,
  `Inner::tv_featured`, `Featured::go_on`, `Inner::follow_game`, `Inner::follow_game_once`,
  `GameRecord`, `Inner::fetch_tv_game`, `Inner::follow_pgn`, `take_pgn_games`, `Spectator::watch`
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `Followed`
- `crates/kchess-core-lichess/tests/lichess/lichess_watch.rs`:
  `a_game_that_ends_keeps_its_final_position` (the description Lichess sends again as a game ends
  has no `fen`; seen 2026-11-15, when the last frame went back to the start and lost the last
  move)
