# 0708. Clean up removes only Chromium's own files, by name, from the profile the Electron app shared

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The Electron app (2026.11.4 and before) shared its profile with KChess, and left Chromium's caches
and web storage in it (`IndexedDB`, `Cache`, `Cookies`, `Local Storage` and the rest), which
nothing has read since KChess became a native app. The one-time import of the Electron app's
data (`store::import`) reads `kchess-data.json` and the earlier database, neither of which is
among these files. The same profile holds KChess's own files, and one of them, `databases`, has
the name Chromium also gives its web databases.

## Decision
`NAMES` lists Chromium's files and folders by their exact names, and only those are measured
(`bytes`) or removed (`remove`); `databases` is not among them. `remove` does not follow links,
tries every name, and returns the first failure while what could be removed stays removed. Both
read or write the file system, so the core runs them on a blocking thread
(`tokio::task::spawn_blocking`), never on the async workers.

## Consequences
A name added to `NAMES` must be one KChess itself never writes into the profile, or Clean up
deletes the player's data. Removing by a pattern or by "everything not ours" would take
`databases` with it. A failed clean-up can leave part of the files; running it again removes the
rest.

## Where
- `crates/kchess-core/src/leftovers.rs`: `NAMES`, `bytes`, `remove`, test
  `only_chromiums_leftovers_are_counted_and_removed`
- `crates/kchess-core/src/facade/system.rs`
- `crates/kchess-core-store/src/store/import.rs`
