# 0333. Your games is rebuilt in the background from the player's games, once they go quiet, and only when their fingerprint changes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
"Your games" (the database `own`, named `OWN_NAME`, whose id `OWN_ID` the explorer's choice of
database keeps) holds the player's own games kept in `kchess.db` (`store::own_games`): the
synced Lichess and Chess.com games and the finished games of Game history. Any store function
can change those games, and a sync writes them as a burst of pages. A rebuild is an import, and
the game database service runs one import at a time. Tests need to hold a rebuild as a long one
would be held.

## Decision
- **Counted writes, then quiet.** Every write that changes the own games is counted
  (`Database::own_games_changes`). The keeper waits until no write has come for `QUIET` (two
  seconds), so a sync's burst of pages is followed once, after its last write, and then writes
  the database again in the background. A pass reads every change counted before it starts.
- **New, then in place.** The first rebuild writes a new file; later ones write in place
  (`import::Target::Replace`), so a search reads the old games or the new ones, never a mix.
- **Fingerprint.** The games' fingerprint is stored as the import's `file` in the database; a
  pass whose games have the same fingerprint writes nothing. The first pass after the core
  starts is such a check, so a database missing or older than the games is written once.
- **No games, no database.** With no own games, or none that could be stored (a variant's,
  say), the file is removed rather than listed empty. Every change re-reads the list of
  databases in every window and forgets cached position searches.
- **Unwritable file.** A file this release cannot write (damaged, or from a newer KChess) is
  only a copy of the games: it is removed and written again from them.
- **One import at a time.** A rebuild waits for a player's import to end; an import that starts
  cancels the rebuild under way (held in `Own::build`), which runs again once the import ends.
- **Never written by hand.** The database is the games': it is never renamed, deleted or
  imported into (`refuse`). Removing the games (signing out, removing an account, deleting
  played games) is how it shrinks or goes.
- **Closing.** Closing the service ends the keeper and waits for it; a rebuild under way is
  cancelled and leaves the database as it was.
- **Memory.** A rebuild holds `TREE_ROWS` (229,376) tree rows in memory, some 15 MB, rather
  than an import's 130 MB: the own games are a few thousand, and a larger tree spills to run
  files as an import's does.
- **Tests.** `settle` looks at the games at once and answers when a pass begun after it has
  finished; `Held` (`Core::own_hold_for_tests`) holds passes once they hold the import slot.

When an import ends, dropping `Importing` wakes a rebuild of "Your games" waiting for it (`own.idle.notify_waiters`).

## Consequences
A new writer of the own games needs nothing more: the count makes the keeper follow. A new
import path must take the import slot so it cancels a rebuild, and a new write to a database
must refuse `OWN_ID`. Raising `TREE_ROWS` costs memory on every rebuild for little gain.

## Where
- `crates/kchess-core-gamedb/src/gamedb/own.rs`: `keep`, `pass`, `claim`, `build`, `fingerprint`, `refuse`, `TREE_ROWS`, `QUIET`
- `crates/kchess-core-store/src/store/mod.rs`: `Database::own_games_changes`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Importing`, `GameDbService::keep_own`, `GameDbService::stop`, `GameDbService::close`
