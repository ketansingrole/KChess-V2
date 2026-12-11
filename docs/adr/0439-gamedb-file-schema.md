# 0439. A game database file names its players and events by id, indexes their words, and stores a game as one byte a move

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A game database can hold millions of games but only a few hundred thousand distinct player and
event names. A search for a player or an event must not read every game, nor every name. Counting
the rows of `games` reads millions of rows. A player's database is made from a Lichess download
that an update must repeat, and a newer release may record that download in a shape this one
cannot read. Building a table's indexes row by row while millions of games go in is much slower
than building them once afterwards.

## Decision
- **Names by id.** A game names its players and event by id (`players`, `events`), each name
  stored once with its folded form (`norm`, from `kchess_domain::gamedb::fold_name`), so a name
  search reads the names rather than the games.
- **Names' words indexed.** `player_words` and `event_words` hold each word of each folded name,
  so a search reads the names whose words start with what was typed from an index
  (`search::names`). The migration that adds them splits the names a file already has on single
  spaces, which holds because a folded name is its words joined by one space.
- **Moves.** A game's moves are `kchess_domain::gamedb`'s one byte a move; the rest of its text
  (`extra`, packed by `notes::pack`) is kept only when the columns cannot write it again. `tree` is the opening tree: one row a
  position and the move played from it, up to `meta.index_depth` plies (`INDEX_DEPTH` by
  default), with the best-rated and the latest game through it.
- **Indexes after the games.** A new database's indexes on `games` (`INDEXES`) are built once its
  games are in (`finish`), not kept up to date row by row.
- **Counts from imports.** Each finished import records how many games it kept, and `info` sums
  those rather than counting `games`.
- **The player's download.** A player's database records the download it was made from as JSON
  (`meta.player`, a `PlayerGames`), which `info` lists and an update repeats. JSON this release
  cannot read, written by a newer one, only loses the update.
- **Lichess databases.** A Lichess database's rating floor is read from its id
  (`lichess-2400`, `lichess::rating_of`).

## Consequences
A change to `fold_name` must keep a folded name as words joined by one space, or the word index
of older files disagrees with new ones. Every place that adds, renames or removes a name must
keep `player_words` and `event_words` in step. An import must record its kept games in `imports`,
or `info` undercounts. A change to `PlayerGames` must leave older JSON readable or accept that
those databases cannot be updated.

## Where
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `MIGRATIONS`, `INDEXES`, `INDEX_DEPTH`, `finish`, `info`, `set_player`
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `names`, `worded`
- `crates/kchess-core-gamedb/src/gamedb/names.rs`
- `crates/kchess-core-gamedb/src/gamedb/edit.rs`
- `crates/kchess-domain/src/gamedb/mod.rs`: `fold_name`
