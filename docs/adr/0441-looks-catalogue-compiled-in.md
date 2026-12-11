# 0441. The board looks and piece sets are a catalogue compiled into the app

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The boards, piece sets, their defaults and the piece slide durations are listed in
`crates/kchess-ui-board/data/looks.json`. The file is checked in and read by this crate's tests,
so a file that does not decode fails the tests before it can reach a player.

## Decision
`looks.json` is included at build time and decoded once into `LOOKS`; a file that does not
decode panics rather than being handled at run time. `boards` and `piece_sets` keep the file's
order, which is the order Settings shows them in. A board's `coordWhite` is the colour of the
coordinate labels on its dark squares and `coordBlack` the colour of those on its light squares.

## Consequences
An edit to `looks.json` must keep it decodable, keep the order players should see in Settings,
and keep `coordWhite` readable on the dark squares and `coordBlack` on the light ones (the cursor
contrast test reads both).

## Where
- `crates/kchess-ui-board/src/board/looks.rs`: `LOOKS`, `BoardLook`, `boards`, `piece_sets`
- `crates/kchess-page-settings/src/appearance.rs`
