# 0520. A clickable element that is not a kit button presses and takes the keyboard as a kit button does

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Rows, tiles, cards, chips, links, text buttons and pictures that open something are clickable
elements drawn by KChess, not GPUI Kit buttons, so they get neither the kit's pressed look nor its
keyboard access. GPUI moves the focus to an element pressed with the mouse; a page whose keys (the
arrows, Space) act on the board would then lose them after a move or a row is clicked. GPUI keeps a
pressed (`active`) state only for an element with an id. A touch press has no hover.

## Decision
- `KeyboardFocus::keyboard_focus` makes the element a Tab stop that Enter and Space click (GPUI
  clicks the focused element), outlined in the given ring colour while the keyboard has it, as the
  kit outlines its buttons. Its left mouse-down handler calls `prevent_default`; it runs before
  GPUI's own focus-on-press for the element, which then stands down, so a mouse press leaves the
  focus where it was, as a native button's does.
- `Pressable` gives the hover style and, while the pointer is held down, a stronger one at once,
  with no transition, as the kit's buttons press. It is implemented only for
  `StatefulInteractiveElement`, since only an element with an id keeps a pressed state.
- `Pressable::press` draws the pressed style over the hover one, so a touch press, which has no
  hover, still shows the hover style under it.
- `Pressable::pressable_ring`, for a picture that opens something (a board), draws a ring around it
  rather than a fill or a fade, so the picture keeps its own colours.
- The square colours drill's two answers, Light and Dark, are drawn by the page in this way, not
  taken from GPUI Kit: the kit's custom buttons only tint, so they cannot be a solid light or dark
  square. The light answer takes the board's light square colour, and the dark one the palette's
  `highlighted`.

## Consequences
A new clickable element that is not a kit button takes `keyboard_focus` and one of the `Pressable`
styles, and needs an id to show its pressed state. Removing the mouse-down `prevent_default` would
take the page's keys away after every click.

## Where
- `crates/kchess-ui/src/widgets/mod.rs`: `KeyboardFocus`, `Pressable`, `Pressable::press`,
  `Pressable::pressable_ring`
- `crates/kchess-page-practice/src/square_color.rs`: `answer`
