# 0675. The palette closes when it loses the keys, and typing opens it only while it has them

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The palette is a search field that opens when it takes the keys (⌘K, ⇧⌘P with `>`, or focus).
Anything else taking the keys would leave it open over the page unless it closes then; VS Code's
quick pick closes then. Closing clears the field's text, and clearing the text is a
change like any other: a change that reopened the palette would undo the close.

## Decision
- `InputEvent::Blur` closes the palette (`open = false`), whatever took the keys.
- `InputEvent::Change` opens it only when the field has the keys, so typing opens it and the
  text cleared by `close` does not.

## Consequences
Something that must keep the palette open while it takes the keys cannot; it has to be part of the
palette. A change to `close` must keep blurring the field, or the cleared text and the blur would
disagree about whether the palette is open.

## Where
- `apps/gpui/src/palette/view.rs`: `CommandPalette::new`, `CommandPalette::close`
