# 0675. The palette closes when it loses the keys, and typing opens it only while it has them

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The palette is a search field that opens when it takes the keys (⌘K, ⇧⌘P with `>`, or focus).
Anything else taking the keys would leave it open over the page unless it closes then; VS Code's
quick pick closes then. Closing clears the field's text, and clearing the text is a
change like any other: a change that reopened the palette would undo the close.

A press outside the palette that moves the keys elsewhere blurs the field, and `Blur` closes it. A
press on a part of the window that takes no focus (the title bar's empty sides) leaves the field
focused, so `Blur` never comes. A press on a result row also takes the keys from the field first:
the field blurs and the palette closes on mouse down, before a click on the row would land. The
open results hang below the field over the page, which clips what it draws in place.

## Decision
- `InputEvent::Blur` closes the palette (`open = false`), whatever took the keys.
- `InputEvent::Change` opens it only when the field has the keys, so typing opens it and the
  text cleared by `close` does not.
- The open panel's `on_mouse_down_out` waits until the press has been handled (`defer_in`) and
  closes the palette only if the field still has the keys; a press that took them is left to
  `Blur`.
- A result row runs its command on left `on_mouse_down`, not `on_click`.
- The panel is drawn `deferred(..)` with priority 1, so the open results paint over the page.

## Consequences
Something that must keep the palette open while it takes the keys cannot; it has to be part of the
palette. A change to `close` must keep blurring the field, or the cleared text and the blur would
disagree about whether the palette is open.

Moving a row's run to `on_click` makes results impossible to pick with the pointer, and drawing the
panel in place brings back the page's clipping.

## Where
- `apps/gpui/src/palette/view.rs`: `CommandPalette::new`, `CommandPalette::close`
- `apps/gpui/src/palette/render.rs`: `CommandPalette::render`, `CommandPalette::palette_item`
