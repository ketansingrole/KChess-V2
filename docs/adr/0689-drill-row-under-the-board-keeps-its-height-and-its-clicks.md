# 0689. A drill's row under the board keeps its height when empty, and its square box keeps its clicks from the page

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Coordinates, Knight paths and Visualise put a row under the board as the game pages do: a box to
type a square where a square is the answer, and Voice at its end. Each drill sizes its board from
the page area less that row. A row that took no room while it had nothing to show would let the
board grow and shrink as a run starts and ends.

The Practice page takes keyboard focus back on any left click inside it while Coordinates, Colors
or Visualise is shown, so its own key handler gets the keys. A click into the square box would
bubble up to that handler and take the keys away from the box just as it got them.

## Decision
- The row is always `widgets::PLAYER_LINE` high, with or without a box or Voice (`row`), and the
  drills reserve `height` under the board whether or not the row shows anything.
- The square box stops the left mouse-down from propagating (`SquareBox::entry`), so the page's
  refocus never sees a click inside the box.

## Consequences
A drill that adds something under the board keeps it inside the row's fixed height or reserves
more in `height`, or its board jumps. A change to the page's refocus on click must keep leaving a
click inside the box alone, or typing a square stops working.

## Where
- `crates/kchess-page-practice/src/under_board.rs`: `height`, `row`, `SquareBox::entry`
- `crates/kchess-page-practice/src/lib.rs`: `PracticePage::render`
