# 0203. Replacing or removing the downloaded Stockfish holds its lock, the engines' suspension and the core's tracker until the files are done

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The managed engine is an executable and its `VERSION` file in one folder, which profiles may
share. Engine owners hold the executable open while they run, and on Windows a file held open
cannot be renamed over. A core call is dropped when its connection closes, which can happen
between the two renames of an install or in the middle of a removal. Dropping the guards then let
the engines start again, let a reinstall into the folder, or let a closing core release its
profile while the files were half replaced, so the next core opened a mismatched executable and
`VERSION`.

## Decision
- Mutations of one folder are serialized by a per-folder lock (`dir_lock`), kept in a map of weak
  references so idle folders are forgotten.
- `EngineHandoff::suspend` resolves only once no engine owner holds the executable; the returned
  `EngineGuard` lets them start again when dropped. It must answer within `exit_deadline`, or the
  install fails and the staged files are discarded.
- Both `publish` and `delete` move the folder lock, the suspension guard and the core's call
  tracker token (`ManagedLocation::keep_alive`, from `Core::tracker`) into one blocking task that
  does the renames or the removal. That task finishes even when the call is dropped, so the
  executable and its `VERSION` are replaced together, and a core closing waits for it before it
  lets the profile go.
- `EngineOwners::suspend` stops the computer's search, the analysis engine and the review engine,
  waits for their processes to exit, and then also waits, bounded by `SETTLE_DEADLINE`, for the
  stopped analysis to end (its final `interrupted` update sent, no longer running) before the
  executable changes. Waiting only for the processes left the analysis still winding down when a
  slow CI run published the replacement; with its engine gone it ends at once, so the wait is short.

## Consequences
A new mutation of the managed folder takes the same lock and moves its guards into the task that
touches the files, never holding them only in the async call. A slow filesystem holds the engines
suspended and the core's close waiting for as long as the rename or removal takes.

## Where
- `crates/kchess-core-engine/src/engine/managed.rs`: `dir_lock`, `EngineHandoff`, `EngineGuard`,
  `ManagedLocation`, `publish`, `delete`
- `crates/kchess-core-engine/src/engine/bridge.rs`: `EngineOwners`, `SETTLE_DEADLINE`
- `crates/kchess-core-base/src/tasks.rs`: `KeyedLocks`
- `crates/kchess-core/src/core.rs`
