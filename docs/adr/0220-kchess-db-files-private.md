# 0220. A database and its `-wal` and `-shm` files are made readable by their owner alone

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Opening a database in WAL mode creates its `-wal` and `-shm` files before KChess can restrict
the database, and SQLite gives them the database's mode as it was then.

## Decision
After opening and migrating, `restrict_database` sets 0600 on the database and on its `-wal` and
`-shm` files. A missing `-wal` or `-shm` is not an error; any other failure is logged.

## Consequences
Every place that opens a database KChess keeps calls `restrict_database` after opening it in WAL
mode. On platforms other than Unix it does nothing.

## Where
- `crates/kchess-core-store/src/store/mod.rs`: `open`, `restrict_database`
- `crates/kchess-core/src/puzzles/mod.rs`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`
- `crates/kchess-core-gamedb/src/gamedb/own.rs`
- `crates/kchess-core-gamedb/src/gamedb/lichess.rs`
- `crates/kchess-core-gamedb/src/gamedb/editing.rs`
