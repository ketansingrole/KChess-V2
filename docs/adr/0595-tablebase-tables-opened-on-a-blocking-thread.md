# 0595. The offline tablebases are opened on a blocking thread

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`Tablebases::tables` hands out the offline Syzygy tables. The first call after the tables
change reads the profile's `tablebases` folder (`Tablebase::add_directory`) under the
tablebases' lock, so it blocks for as long as listing and opening the files takes. The core
runs on tokio, whose async worker threads serve every other call meanwhile.

## Decision
Every caller of `Tablebases::tables` calls it from a blocking context: inside
`tokio::task::spawn_blocking`, or inside a database read that already runs off the async
threads (`read_async`). The game database's insights and Your games' endgames open the tables
inside the same blocking task that reads the games, not before it.

## Consequences
A new caller must not call `Tablebases::tables` on an async thread, even to check whether the
tables are present before starting blocking work. Opening the tables inside the task means a
missing table set is found only once the task has started.

## Where
- `crates/kchess-core-store/src/tablebase/mod.rs`: `Tablebases::tables`
- `crates/kchess-core-gamedb/src/gamedb/references.rs`: `GameDbService::insights`, `GameDbService::your_endgames`
- `crates/kchess-core-engine/src/engine/review/scores.rs`
- `crates/kchess-core/src/facade/games.rs`
