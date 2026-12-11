# 0322. A drag is followed across the whole window, and a release that slips past ends it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A dragged piece must follow the pointer anywhere in the window, not only over the board. GPUI's
window-wide mouse listeners are registered while a frame is painted, so the press's own frame has
none yet: a quick release arrives before they exist. A release can also arrive before the frame
that registers them, and so be missed.

All the pointer moves of a quick drag may arrive before the board is listening for them, so a
drag can reach its release with `Drag::moved` never set.

## Decision
While a piece is dragged, `follow_drag` registers window-wide move and release listeners from the
canvas's paint each frame. The board's own `on_mouse_up` and `on_mouse_up_out` for the left
button stay too, so a quick release lands. A window-wide move with the left button no longer
pressed is a release this listener missed, and ends the drag where the pointer is.

`ChessBoard::release` therefore also measures the release point against the press
(`moved_far_enough_to_drag`) before deciding whether the press was a drag.

## Consequences
Both sets of release listeners must stay, and each must carry the Ctrl state to `release`.

## Where
- `crates/kchess-ui-board/src/board/view.rs`: `follow_drag`, `on_pointer`
- `crates/kchess-ui-board/src/board/input/pointer.rs`: `ChessBoard::release`
