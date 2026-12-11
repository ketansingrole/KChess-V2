# 0313. Following, notes, bookmarks, imports and player lists follow what Lichess's endpoints do

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Each of these endpoints has a behaviour of Lichess's own that the obvious request gets wrong:

- `POST /api/users` takes at most 300 names a request, and leaves out names it does not know.
- `/api/player/top/{n}/{perf}` shows at most 100 players.
- `/api/player/autocomplete` searches names only from three characters.
- `/api/user/{u}` read with an account's login carries whether that account follows and blocks
  the player; there is no separate relation endpoint to read.
- `/api/rel/...` needs the `follow:write` scope; a login made before KChess asked for it lacks it.
- `POST /api/user/{u}/note` keeps every note it is sent, so a note sent twice is kept twice.
- `/bookmark/{id}` toggles the bookmark unless told the state (`v`).
- `/api/games/export/imports` sends the account's imported games newest first, each as it was
  imported (so some do not read as PGN), and every game's tags start with its `Event` tag.

## Decision
- `Lichess::profiles` asks in chunks of `USERS_PER_REQUEST`; `Lichess::leaderboard` asks for
  `LEADERBOARD_SIZE`; `Lichess::search_players` answers nothing under `SEARCH_MIN` characters.
- `Lichess::relation` reads the profile as the account, and takes `following` and `blocking`
  from it.
- `Lichess::set_relation` needs `follow:write`; a login without it is asked to reconnect.
- `Lichess::add_player_note` sends the note once and never again on its own.
- `Lichess::set_bookmark` always sends the state, so the request means the same however often it
  arrives.
- `Lichess::imported_games` stops the download once it holds more than `IMPORTS_MAX` `[Event `
  tags: one more than the most kept means the last kept game is whole. `read_imports` keeps the
  first `IMPORTS_MAX` games that read with moves or a set-up position, so they are the newest.

## Consequences
A larger chunk, leaderboard or shorter search is refused or answered short by Lichess. Retrying
a note duplicates it; sending a bookmark without `v` flips it back on a repeat. Counting games
by another marker than the `Event` tag can cut the last game kept.

## Where
- `crates/kchess-core-lichess/src/lichess/social.rs`: `USERS_PER_REQUEST`, `LEADERBOARD_SIZE`,
  `SEARCH_MIN`, `IMPORTS_MAX`, `Lichess::relation`, `Lichess::set_relation`,
  `Lichess::add_player_note`, `Lichess::set_bookmark`, `Lichess::imported_games`, `read_imports`
- `crates/kchess-core-lichess/src/lichess/oauth/scopes.rs`
