# 0492. A game file is read off the main thread, only from a regular file, up to 2 MB

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A game file on a stalled network folder, read on the main thread, froze every window. Opening a
FIFO named `.pgn` waits for a writer that may never come. A `.pgn` symlink to `/dev/zero` (or a
FIFO) reports a length of 0, and was read until memory ran out.

## Decision
`choose_game_file` reads the chosen file with `read_game_file` on a background task.
`read_game_file` accepts only `.pgn`, `.fen` and `.txt`, refuses a path whose metadata is not a
regular file before opening it, checks the opened file is regular and at most `DROPPED_MAX`
(2 MB), and stops the read past that limit whatever length the file reported.

A file dropped on the window is read with `read_game_file` on a background task too, for the same
reason (`open_dropped`).

## Consequences
Every check stays: the metadata check before opening (FIFOs), the check on the opened file and the
bounded read (devices and symlinks). The tests
`a_fifo_named_like_a_game_is_refused_without_waiting` and `a_device_behind_a_game_name_is_refused`
hold the two failures.

## Where
- `crates/kchess-ui-board/src/export.rs`: `choose_game_file`, `read_game_file`, `DROPPED_MAX`
- `apps/gpui/src/links.rs`: `open_dropped`
