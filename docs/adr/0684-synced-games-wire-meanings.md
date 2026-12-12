# 0684. The synced games' wire types carry meanings their names do not show

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The synced-game contract types (`crates/kchess-contracts/src/types/games.rs`) cross the wire
between the core and every frontend, and `LichessGame` is saved in the profile, so their field
names cannot change. Several fields carry a form, a key casing or a scope that name and type do
not show, and the core, the store and the game pages rely on it.

## Decision
The core fills the types with these meanings, and frontends rely on them.

- `LichessGame` is a game seen from its account's side: `color` is the account's colour,
  `opponent` and `opponent_rating` the other player's, `player_rating` and `rating_diff` the
  account's. `status` is Lichess's status (`started`, `mate`, ...) as Lichess sent it, kept even
  when it is one KChess does not know. `moves` is the SAN moves separated by spaces. `pgn` is
  filled only by `gamePgn`; list rows leave it out.
- `LichessGame::rated_game` is the game as a rating history counts it: only a rated game, with
  the account's rating after it (`player_rating` plus `rating_diff`).
- `GameResultFilter` filters games by result (`win`, `loss`, `draw`); a value it refuses names
  the type `GameResult` (`expecting = "enum GameResult"`), as the recorded checks of the wire
  did, so the refusal text has not changed.
- `GamePageQuery.account` is one account's games, a Lichess username or `name@chess.com`;
  `search` matches part of an opponent's name or an opening's, and a blank search is no search.
  `GamePage.total` counts the games the filters match on every page, not only this one.
- `GameLibraryOverview.by_account` is keyed by lower-cased account; `versus` holds the connected
  accounts' games against each added player, keyed by that player's lower-cased name.
- `UploadedGame` is a game the account imported to Lichess, as its PGN reads; its `date` is as
  the PGN dates it (`2026.11.02`, with `??` for what is unknown). `ImportedGame` is a game just
  uploaded to Lichess, with the address of its page.

## Consequences
A change to the code that fills or reads these types keeps each meaning, or changes every reader
in the same change. Profiles saved by an earlier release are read with the same meanings.
Renaming the `GameResult` in the refusal changes what a frontend is told.

## Where
- `crates/kchess-contracts/src/types/games.rs`: `LichessGame`, `LichessGame::rated_game`,
  `GameResultFilter`, `GamePageQueryFields`, `GamePage`, `GameLibraryOverview`, `UploadedGame`,
  `ImportedGame`
- `crates/kchess-core-store/src/store/games.rs`: `game_library_overview`
