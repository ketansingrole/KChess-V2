# 0415. Repertoire keeps only the latest read or write of its misses and schedule

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The repertoire trainer reads the profile's missed moves and spaced-repetition schedule, and every
write it sends (a recorded miss, Forget mistakes, a reviewed line) answers with them whole. The
core answers these in any order: an earlier one answering after a later one would put back what
the later one replaced, such as a recorded miss's answer arriving after Forget mistakes and
bringing the forgotten misses back.

## Decision
Every read and write of the misses and schedule starts a turn of one epoch
(`Repertoire::misses_read`, a `crate::loading::Epoch`). An answer replaces `misses` or `schedule`
only while its turn is still the current one.

`Repertoire::review_line` records a finished line in its own copy of the schedule at once, before
the core answers, so the next line is chosen by it; the core's answer then replaces the schedule if
its turn is still current.

## Consequences
A new call that answers with the misses or the schedule must start a turn and check `is_current`
before it writes them; one that writes without it can undo a newer change.

## Where
- `crates/kchess-page-practice/src/repertoire/mod.rs`: `Repertoire::misses_read`
- `crates/kchess-page-practice/src/repertoire/misses.rs`: `Repertoire::load_misses`, `Repertoire::adopt_misses`, `Repertoire::clear_misses`, `Repertoire::keep_misses`
- `crates/kchess-page-practice/src/repertoire/drill.rs`: `Repertoire::review_line`
