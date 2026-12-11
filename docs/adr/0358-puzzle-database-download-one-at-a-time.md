# 0358. One puzzle database download runs at a time, and its end reaches the windows before the next one starts

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every window shows the puzzle database download from its `puzzledb:progress` events, with a Cancel.
Bugs seen:
- A download whose caller went away mid-download never reported its end: the other windows kept
  showing it downloading, with a Cancel that did nothing.
- An end reported after the download's slot was freed could land after a download another window
  started meanwhile (2026-11-24), and hide that download's progress and Cancel.
- A window that read the status on hearing a failure found the download still running, and
  nothing told it otherwise afterwards.
- A task that panicked holding the running download's lock poisoned it, and the poisoned lock read
  as no download: `delete` then cleared the database under the download's writes.
- A server that stops sending held the "downloading" state until the user cancelled.

## Decision
The running download sits in one slot (`Inner::running`). `Installing` is a drop guard: however
`install` ends, including when its caller is dropped, it cancels the download, frees the slot and
reports the end, a cancellation when no other end was set. Freeing the slot and reporting the end
happen under `Inner::ending`, which the next download also holds to claim the slot, so the slot is
free before the end is reported and the end comes before the next download's first progress. A
poisoned slot still reads as the download it holds. The download fails after `DOWNLOAD_SILENCE`
without a byte, and brings at most `MAX_DOWNLOAD`. A cancelled install resolves with the current
status, not an error: callers tell cancel from completion by the `cancelled` or `done` phase of
`puzzledb:progress`.

## Consequences
A change to the download must keep the end reported exactly once, under `ending`, after the slot
is freed; and `delete` must refuse while the slot holds a download, poisoned or not.

## Where
- `crates/kchess-core/src/puzzles/mod.rs`: `Installing`, `Inner`, `Inner::running`, `PuzzleService::install`, `PuzzleService::download`, `DOWNLOAD_SILENCE`, `MAX_DOWNLOAD`, `a_downloads_end_is_reported_before_the_next_one_starts`, `a_download_whose_lock_was_poisoned_still_counts_as_running`
