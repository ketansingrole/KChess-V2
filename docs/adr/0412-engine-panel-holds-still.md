# 0412. The engine panel holds still while the search updates it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The engine's head and lines change many times a second while a search runs: the score changes as
the search deepens, a spinner comes and goes, lines arrive one by one, and a score can be left over
from a position the engine no longer looks at. Anything that resizes with them moves the text and
controls around it.

## Decision
- A line still to come holds its place in the shape of one (`pending_row`): a score chip and a
  bar of moves, pulsing (still with reduced motion), with its moves' width varying row by row
  (`PENDING_WIDTHS`) so the rows read as lines of moves rather than one block. The row does not
  move when its line arrives.
- Scores, in a line's chip and the head, and the status use tabular figures
  (`widgets::tabular`).
- The head's score sits at the row's end, where its width changing moves nothing, in a box at
  least 72 px wide, wide enough for "−12.45": a longer score grows into it.
- The spinner's place before the status is kept when there is no spinner (`SPINNER_SLOT`), and
  the engine's name is indented past it, in line with the status.
- `EngineHead::live` is true when the engine is on and its score is for the position shown, not
  left over; a score that is not live is dimmed.

## Consequences
A change to the head or the lines must keep their sizes independent of the score, the status, the
spinner and how many lines have arrived.

## Where
- `crates/kchess-ui-board/src/engine_view.rs`: `pending_row`, `PENDING_WIDTHS`, `LinesView::rows`, `LinesView::line_row`, `EngineHead`, `engine_head`, `SPINNER_SLOT`
