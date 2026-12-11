# 0407. A move list scrolls the shown move into view the least, once per move, and asks for the next frame

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A scoresheet must keep the move on the board in view as the player steps through the game and
as new moves are played. The move's place in the list is only known while drawing. GPUI draws a
scroll offset set while drawing in the next frame, and ignores `refresh` while drawing: a White
move, which starts a new row, stayed below the list until the next move redrew it.

## Decision
- `reveal` is a canvas drawn over the shown move's cell. When its `due` says the move was just
  shown, it scrolls the list the least that brings the cell into view with an 8 px margin, as a
  browser's `scrollIntoView({ block: 'nearest' })` does, then calls
  `Window::request_animation_frame` so the next frame shows the new offset.
- `MovesList` keeps, per list, the ply it last brought into view (`Follow`), so it scrolls only
  when the shown ply changes and leaves the player's own scrolling alone otherwise.
- Before the first move (ply 0), the first move is the one kept in view: the top of the list.

## Consequences
The frame request is one frame for a scroll made at once, not motion, so it carries a
`gpui-lints: allow(unreduced_motion)` marker. Replacing it with `refresh` or a notify while
drawing brings back the new row left out of view.

## Where
- `crates/kchess-ui-board/src/widgets/moves.rs`: `reveal`, `Follow`, `MovesList`
