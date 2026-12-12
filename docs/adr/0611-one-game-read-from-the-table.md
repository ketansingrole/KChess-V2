# 0611. One game is read by its id from the table, not through an index

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Opening a game, a lookup's best game and a report's games read one game's row by its id, through a
cached prepared statement. The `games_replay` index starts with the id, so SQLite could read the
row through it. SQLite weighed that index by the id it was given, from the database's statistics,
so the statement was prepared again for each game it read.

## Decision
The statement that reads one game by its id (`search::one_game`) names the table `NOT INDEXED`, so
SQLite reads the row by the table's own key and the cached statement is prepared once.

## Consequences
A change to that statement, or a new index whose first column is the id, must keep a one-game read
off the index, or every game read prepares its statement again.

## Where
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `one_game`
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`
- `crates/kchess-core-gamedb/src/gamedb/opening.rs`
- `crates/kchess-core-gamedb/src/gamedb/report.rs`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `games_replay`
