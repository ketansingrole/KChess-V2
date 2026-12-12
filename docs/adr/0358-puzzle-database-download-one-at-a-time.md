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

In a window, the end of a download heard on `puzzledb:progress` arrives on its own channel, apart
from the download's answer and from status reads. A window that had read the status as busy kept
showing the download running, with a Cancel that did nothing, after the window that started it
closed or the download failed. An end heard after the download's answer once left the progress on
the card for good (Linux CI, 2026-11-26).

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

A window's `PuzzleDb::progressed` treats a terminal phase as the end whatever an earlier status
read said: it clears its progress (as the download's answer does), marks the kept status not busy,
and reads the status again, since a read still on its way is out of date.

The download streams Lichess's whole puzzle file and samples it as it comes, so its size is not
known before it starts. The room it asks for first is `PUZZLE_DATABASE_TAKES`, 400 MiB: about a
300 MB sample and the database kept from it, as the engine (`ENGINE_TAKES`) and the voice model
(`MODEL_TAKES`) name theirs.

## Consequences
A change to the download must keep the end reported exactly once, under `ending`, after the slot
is freed; and `delete` must refuse while the slot holds a download, poisoned or not.

## Where
- `crates/kchess-core/src/puzzles/mod.rs`: `Installing`, `Inner`, `Inner::running`, `PuzzleService::install`, `PuzzleService::download`, `DOWNLOAD_SILENCE`, `MAX_DOWNLOAD`, `a_downloads_end_is_reported_before_the_next_one_starts`, `a_download_whose_lock_was_poisoned_still_counts_as_running`
- `crates/kchess-ui-data/src/puzzle_db.rs`: `PuzzleDb::progressed`, `PUZZLE_DATABASE_TAKES`, `install`
