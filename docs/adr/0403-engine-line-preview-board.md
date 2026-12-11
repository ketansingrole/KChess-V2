# 0403. An engine line's move previews its position in a board that stays under the lines

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Pointing at a move in an engine line shows the position it reaches. A tooltip per move closes and
opens again as the pointer crosses from move to move and over the gaps between moves, so the board
flickers and jumps. The engine keeps searching while the pointer rests: a deeper search may change
the line under the pointer, so the move once pointed at may no longer be in it.

## Decision
`LinePreview` holds the line's index and its moves up to the move pointed at, and one board. It
shows at once when a move is hovered and moves that board on to each move rather than opening a
new one. The hover that hides it is on the whole list of lines (`engine-lines`), so it stays
while the pointer is anywhere over the lines, gaps included, and goes when the pointer leaves
them. The board is drawn under the lines, anchored in line with where the moves start
(`MOVES_X`: the row's padding, the score chip and the gap after it), so it holds still from move
to move. `LinesView::render` shows the preview, and marks its move, only while the line at that
index still starts with the moves that led to it and the search has not ended.

## Consequences
A change to the score chip's width, the row's padding or its gap must keep `MOVES_X` in step. A
preview must not outlive the line it was taken from: the check against the line's current moves
stays wherever the preview is read.

## Where
- `crates/kchess-ui-board/src/engine_view.rs`: `LinePreview`, `LinesView::render`, `LinesView::move_chip`, `MOVES_X`
