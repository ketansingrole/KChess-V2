# 0695. The board's size handle measures a drag from the press and takes no press from the square under it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The board pages size the board with a handle in its bottom-right corner, drawn as a corner
bracket as a window's size grip reads. Two things went wrong with a plain GPUI drag:

- A press on the handle also reached the square under it: the piece there was picked up, and
  the drag was played as its move.
- GPUI starts a drag only once the pointer has moved a little. Measured from where the drag
  started, the board lagged the pointer by that distance for the whole drag.

The chosen size is a view preference (`kchess_ui_app::board_size`), so every board page and
every KChess app on the profile draws the board at that size, and the layout
(`kchess_ui_nav::play_layout`) reads it there without needing the board.

## Decision
- The handle `occlude`s, so the square under it takes no press from it.
- The drag is measured from where the button went down: `on_mouse_down` records the pointer and
  the board's measured side (`board_size::start_drag`), and each drag move sizes the board from
  that point (`board_size::drag_to`). Releasing keeps the size (`board_size::finish`); a double
  click makes the board as large as fits again (`board_size::fit_again`).
- The drag shows nothing under the pointer (`NoDragPreview`): the board itself resizes as it goes.
- A drag is clamped to the fit of the window it is made in: each window keeps its own sizing
  (`board_size::fitted` records the room its layout had), so a drag in one window leaves another
  window's board alone.
- Releasing at the largest size that fits (within a pixel) keeps no size (`board_size::finish`
  writes `None`), so the board then grows with a larger window or page rather than staying at the
  size it had when the drag ended. Nothing kept means as large as the page allows; a kept size is
  still made smaller by a window too small for it.

## Consequences
A change to the handle must keep it occluding and keep measuring from the press, not from the
drag's start. Sizing lives in `kchess-ui-app`, so the layout can read it without the board crate.

A change to `finish` must keep storing `None` at the fit, or a board dragged to full size stops
growing with the window.

## Where
- `crates/kchess-ui-board/src/board/size.rs`: `resizable`, `NoDragPreview`, `HANDLE_SIDE`
- `crates/kchess-ui-app/src/board_size.rs`: `start_drag`, `drag_to`, `finish`, `fit_again`, `fitted`, `chosen`
- `crates/kchess-ui-nav/src/play_layout.rs`
