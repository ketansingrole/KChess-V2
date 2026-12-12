# 0038. The editor's voice bar sits at the start of its row

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The line that appears once voice is on grows away from the button. With the bar at the end of its row, it pushed the button across the row.

The same holds for the shared voice bar. Dropped to its icon once voice was on, the Voice button
shrank 68 px away from the pointer that turned it on, and the next click missed it. Beside the
move box, the bar's status line and its error recovery took the line's 60% of the row and pushed
the bar past its end.

## Decision
The voice bar sits at the row's start, as the trainers place it.

The shared voice bar keeps the Voice button named "Voice" on and off alike. A bar at the end of
its row (`Bar::end`, beside the move box) puts the Voice button last, so what appears beside it
once voice is on grows away from it. A bar that is not `Bar::inline` leaves its status line and
recovery actions out of the row; the page shows `voice_line` on a row of its own under the board,
wrapping rather than cut off.

## Consequences
Moving it to the end makes the button move when voice turns on.

Changing the button's label by state, or putting the line back in a row that ends at the move
box, moves the button from under the pointer again.

## Where
- `crates/kchess-page-editor/src/draw.rs`: `EditorPage::render_board_column`
- `crates/kchess-ui-audio/src/voice/bar.rs`: `Bar::end`, `Bar::inline`, `voice_bar`, `voice_line`
