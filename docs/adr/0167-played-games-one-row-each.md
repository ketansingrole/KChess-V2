# 0167. Played games are stored one row each, within the limits the single archive document had

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Played games were once one archive document, rewritten whole on every move. A move's save should
rewrite and read only its own game, yet the game history's limits were defined on that document's
size and count.

## Decision
Each played game is a row of `archived_games`. `write_game` reads the other games' count and size
from the `idx_archived_games_size` index alone, never their text, and adds the overhead the archive
had as one document (`one_document_archive_overhead`), so the limit stays what it was. When the
history is full the save is refused with `GAMES_FULL`: older games are never silently discarded to
make room for a new one.

## Consequences
The size query must stay answerable from the index. A full history is the player's to export and
clear; the store never drops a game on its own.

## Where
- `crates/kchess-core-store/src/store/library.rs`: `write_game`, `ARCHIVE_SIZE`, `one_document_archive_overhead`, `GAMES_FULL`
- `crates/kchess-core-store/src/store/migrations.rs`: `MIGRATIONS` (`idx_archived_games_size`)
