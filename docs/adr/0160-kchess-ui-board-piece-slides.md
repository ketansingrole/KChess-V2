# 0160. Pieces slide as Chessground animates, and only when a slide can keep up

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Chessground's `animate` pairs each piece that left a square with the nearest square a like piece
arrived on, fades the pieces taken (`fadings`) and eases cubic in, then out. When positions come
faster than a slide (an arrow key held through a game, moves played back quickly), restarting
each slide keeps the pieces always in motion and behind the moves. A flipped board has no
sensible slide. Reduce motion must still stop all movement. A display draws frames on its own clock
(a 120 Hz screen at 120 Hz), but a hidden window or a test's window draws no more frames.

## Decision
`slides` pairs pieces as Chessground does, and more than four pieces moving is a new position,
not a move, so nothing slides. `fadings` keeps the pieces taken faded on their squares until the
slide ends. `Animation::progress` eases cubic in, then out. `slides_now` slides only with a
nonzero Settings speed, Reduce motion off, no slide still under way and the board not turned. The
frames between are drawn on the display's clock, `render` asking for the next while a slide runs;
the timer `ChessBoard::animate` spawns only ends the slide. The slide is timed by the executor's
clock, so in tests it holds still until the test moves the clock. A move the board played at
once and the page refused stops sliding when it is put back (`ChessBoard::undo_move`).

## Consequences
Slides never queue up behind fast navigation, and tests of slides advance the executor clock.
The timer must stay, or a hidden window keeps a slide forever.

## Where
- `crates/kchess-ui-board/src/board/mod.rs`: `Animation`, `slides_now`, `slides`, `fadings`, `ChessBoard::animate`, `ChessBoard::undo_move`
- `crates/kchess-ui-board/src/board/view.rs`
