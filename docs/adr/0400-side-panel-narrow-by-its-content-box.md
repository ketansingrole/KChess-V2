# 0400. A side panel is narrow when its content box is at most 400 px, and then puts two actions per row

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The panel beside a board holds a row of actions. In a narrow panel one
row of them is cramped. The rule was a CSS container query, `@container side-panel
(max-width: 400px)`, which reads the panel's content box: inside its 16 px padding and 1 px
border on each side.

## Decision
- `is_narrow` takes the panel's outer width, takes off 34 px (`PANEL_PADDING_AND_BORDER`: twice
  16 px padding and 1 px border) and compares it with 400 px (`NARROW_PANEL`). A width of zero,
  not yet measured, is not narrow.
- `panel_actions` shares one row equally; in a narrow panel it wraps two actions per row, an odd
  one out taking the whole row. An action made with `fit` (an icon button such as Flip) keeps its
  own width.

## Consequences
This is a breakpoint on the panel's own width, not a window size class, so the panel's actions
follow the panel whatever the window does; it is a second kind of breakpoint beside the size
classes. A change to the panel's padding or border must change `PANEL_PADDING_AND_BORDER`.

## Where
- `crates/kchess-ui-board/src/widgets/moves.rs`: `is_narrow`, `NARROW_PANEL`,
  `PANEL_PADDING_AND_BORDER`, `panel_actions`, `fit`
- `crates/kchess-page-computer/src/draw.rs`, `crates/kchess-page-local/src/draw.rs`: callers of
  `is_narrow`
