# 0434. Coordinates shows the square to find over the board, its run first, and answers keys once

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess shows the square to find in large text over the board, so no row above the board takes
height, and the Coordinates drill has no player lines either. GPUI text has no shadow, and plain
white text is hard to read on light squares. With Practice only some files & ranks on, the
settings fill the side panel. A key typed in Name the square's box is also a key down on the page.
The voice control lives in Name the square's row under the board.

## Decision
- `Coordinates::render_prompt` draws the target and the next square over the board through
  `shadowed`: dark copies of the text, offset by a pixel or two, stand in for a text shadow.
- The board is sized around the row under the board alone.
- While a run is under way, its clock, score and answer buttons come first in the panel, above
  the settings.
- `Coordinates::key` ignores keys while the answer box has focus: the box answers them, and
  answered here too they would count twice.
- Leaving Name the square turns voice off, as its control goes away.

## Consequences
Text drawn over the board keeps its halo copies until GPUI can shadow text. Any new key handling
on the page must leave the box's keys to the box.

## Where
- `crates/kchess-page-practice/src/coordinates.rs`: `shadowed`, `Coordinates::render_prompt`, `Coordinates::key`, `Coordinates::mode_pills`, `Coordinates` `render`
- `crates/kchess-page-practice/src/under_board.rs`: `height`
