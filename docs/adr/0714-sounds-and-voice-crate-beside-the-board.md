# 0714. Sounds and voice live in their own crate beside the board crate

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Move and game sounds (`sound`), moves said aloud (`voice`) and the microphone (`microphone`) depend
on the design system (`kchess-ui`) and the app's services (`kchess-ui-app`), and never on the board.
The board and the pages still need them.

## Decision
They sit in `kchess-ui-audio`, beside `kchess-ui-board` rather than inside it, so the crate builds
in parallel with the board. The board crate re-exports them, and the board and the pages reach them
as `kchess_ui_board::{sound, voice, microphone}` (and `SpaceTalks`). The audio crate's root imports
the design system's and the app services' modules under the names its modules use (`theme`,
`widgets`, `core`, `log`, `settings`, `slow_calls`).

## Consequences
`kchess-ui-audio` must not depend on `kchess-ui-board`: that would put it back on the board's build
path and make a cycle with the re-export. Code that needs the board stays in the board crate.

## Where
- `crates/kchess-ui-audio/src/lib.rs`: crate root
- `crates/kchess-ui-board/src/lib.rs`: `pub use kchess_ui_audio::{SpaceTalks, microphone, sound, voice}`
- `tooling/xtask/src/boundaries/beside_board.rs`: `BESIDE_THE_BOARD`
