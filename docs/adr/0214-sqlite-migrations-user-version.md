# 0214. A SQLite file's migrations are counted by its user_version, each in its own transaction

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A file must know which of its migrations it has had, and a file that a newer release migrated must
not be changed by an older one. SQLite's `PRAGMA` statements take no bound parameters.

## Decision
`migrate` applies each migration the file has not had in one transaction together with its new
`user_version`, written into the `PRAGMA` text from the loop index (never from user input). A
file whose `user_version` is past the list is refused with the caller's `newer` message.

## Consequences
Migrations are only ever appended: their position is their version. Anything formatted into a
`PRAGMA` must stay a value the code made, never one a person or a file supplied.

## Where
- `crates/kchess-core-store/src/store/sql.rs`: `migrate`, `schema_version`
- `crates/kchess-core-store/src/store/migrations.rs`
