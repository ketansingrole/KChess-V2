# 0433. A coordinates run keeps a best per mode, length and voice, and only when timed over the whole board

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Coordinates drill trains the board as Lichess does: find a square that is named, or name one
shown on the board, by its buttons, by typing it or by saying it. Saying a square takes longer
than typing it, so spoken and typed scores are not comparable. An untimed score only grows with
the time taken, and practising only some files and ranks makes some runs easier than others.

## Decision
A run's best is kept under a name made of its mode and length: `find`, `name`, or `name-voice`
for a Name the square run started with voice on. `Coordinates::finish` saves nothing for an
untimed run or a run on chosen files and ranks only, and the results say why.

A run started with voice on waits until the microphone and model are ready, so its clock never
runs while the voice still loads; the start shows as loading meanwhile, and the run starts once the
voice listens. Coordinates, Square colors and Knight paths share that one wait through their voice
`Control` (`holds_start`, `ready_to_start`, `waiting_to_start`), and changing mode drops it
(`stop_waiting_to_start`). The test
`a_run_waits_for_the_voice_to_load_and_starts_once_it_listens` holds it.

## Consequences
The record names are stored with each run, so renaming one loses its history. A new way of
answering that is slower or easier than typing needs its own name, or must not be recorded.

## Where
- `crates/kchess-page-practice/src/coordinates.rs`: `record_base`, `Coordinates::finish`, `Coordinates::with_results`
- `crates/kchess-ui-audio/src/voice/control.rs`: `Control::holds_start`, `Control::ready_to_start`, `Control::waiting_to_start`, `Control::stop_waiting_to_start`
- `crates/kchess-page-practice/src/coordinates.rs`, `square_color.rs`, `knight.rs`: `start`
