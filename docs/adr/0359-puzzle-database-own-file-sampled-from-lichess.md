# 0359. The offline puzzles are a sample of Lichess's puzzle file, kept in `puzzles.db`, which the puzzle service alone writes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess publishes every rated puzzle as one CC0 file, compressed some 300 MB (2026). Storm, Streak,
Rush and offline practice must work without that file once it is downloaded. Earlier releases kept
the puzzles in `kchess.db`, the main database. A main database the store has not migrated yet has
no puzzle tables to read. Test profiles and fixtures cannot reach Lichess's file.

The puzzle database counts as installed while `puzzle_meta` records a count above zero
(`read_status`, `require_installed`). A compaction that failed (no room for its copy) once failed
the deletion it followed, though the puzzles were gone, and the windows went on offering them.

## Decision
The puzzle service streams the file once, keeps a sample (`kchess_domain::puzzle::Sampler`) and
stores it in its own `puzzles.db`, which no other part of the core writes. On its first open it
copies the puzzles of `kchess.db` (`open`) and marks the copy done in `worker_meta`; `kchess.db`
is left intact as a fallback. When `kchess.db` has no puzzle tables yet, the copy is not marked
done and is tried again on a later open. Deleted puzzles are not copied again. Deleting the puzzles
compacts the file afterwards; a compaction that fails is only logged, as the puzzles are gone
either way. `write_database` writes a sample as a finished download leaves it, for test profiles
and fixtures.

`clear_stored` deletes the puzzles and their metadata in one transaction, so the puzzles are
never gone while the metadata still says installed; `compact` (`VACUUM`) is a separate call that
gives the space back to the file rather than leave it for reuse. A new sample replaces the stored
one in one transaction (`store_sample`), so a failed or cancelled import keeps the old puzzles.

## Consequences
Puzzle writes have one owner, so they go through the puzzle service's lane and never through the
main store. The import from `kchess.db` must stay one-time once marked, and must not be marked
while the tables are missing, or an unmigrated main database loses its puzzles for good.

## Where
- `crates/kchess-core/src/puzzles/mod.rs`: `open`, `write_database`, `PuzzleService::delete`, `PuzzleService::download`
- `crates/kchess-domain/src/puzzle.rs`: `Sampler`
- `crates/kchess-core/src/puzzles/queries.rs`: `clear_stored`, `compact`, `store_sample`,
  `read_status`, `require_installed`
