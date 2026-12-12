# 0403. The analysis board holds still as the opening name, the engine and won material come and go

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
On the analysis page several things around the board and the move list appear and disappear as
the player steps through moves or turns the engine on and off: the opening's name above the move
list (blank at the start and out of book), the evaluation bar beside the board, and the pieces
each side has won. When the opening's line was shown only once an opening was named, it pushed
the moves under the pointer down a line as the player stepped off the start, and up again on the
way back. A bar or a row that took its space only when shown would move the board the same way.

## Decision
- The opening's line is always drawn while openings are named (standard chess, with Settings
  showing their names), one line high: a non-breaking space stands in for a missing name.
- Where the evaluation bar is hidden, the board's row keeps the bar's width and the gap after it
  as padding, so the board does not move as the engine turns on and off.
- What each side has won is shown as in a game: the far side's in a row of its own above the
  board, which keeps its height (`MATERIAL_ROW`) when empty, and the near side's beside the move
  box.
- A followed broadcast board keeps the bar's room beside it whether or not the bar shows, as the
  analysis board does. Its row stretches its items (`items_stretch`): the bar has no height of
  its own, and centred it had no height at all.

## Consequences
Anything added around the analysis board or above the move list that comes and goes must keep its
space while absent, or the board and the moves under the pointer jump.

## Where
- `crates/kchess-page-analysis/src/view.rs`: `AnalysisPage::render_moves`, `AnalysisPage::render`
- `crates/kchess-page-analysis/src/lib.rs`: `MATERIAL_ROW`, `EVAL_GAP`
- `crates/kchess-ui-board/src/engine_view.rs`: `EVAL_BAR`
- `crates/kchess-page-watch/src/broadcasts/draw.rs`: `WatchPage::broadcast_game`
