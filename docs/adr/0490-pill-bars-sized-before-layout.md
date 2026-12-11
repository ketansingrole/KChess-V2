# 0490. A pill bar's rows and height are worked out as it draws, at one fixed pill size

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A bar of pills left to wrap itself is only as tall as it turns out once laid out: whatever was
sized below it (a page's board) is sized a frame before the bar's height is known. A column or a
block stretches its child to its width, so a page header's tabs put straight into one were as
wide as the page: Game history's tabs were 995 px wide in a 1320 px window. GPUI lays a pill out
on whole pixels, so a pill measured a fraction of a pixel short squeezes its label. Pill bars sit
beside the kit's fields, selects and buttons, which are its default size, 32 px tall. A segmented
choice in a 300 px panel has to hold a panel's five lengths, or two modes with icons, on one row.
The accent colour marks a page's main action.

## Decision
- A page's tabs above its board decide their rows as they draw: `PillRows::new` measures each
  full-size pill with the window's font (`pill_width`, which rounds up to a whole pixel), fills
  rows in order, then evens them out (`PillRows::balanced`); `pill_bar` draws exactly those rows
  and `PillRows::height` gives the bar's height before layout.
- Every bar is 32 px with its border: a 26 px pill (`PILL_HEIGHT`) inside 2 px of padding
  (`BAR_PADDING`) and a 1 px border (`BAR_BORDER`).
- `header_pills` puts its pills in a row of their own, so they are only as wide as their labels.
- Rows of pills take another row rather than run past the edge (`pill_row`), except segments: one
  row whatever its width, each segment its label's width and an equal share of the room left, and
  a label that still does not fit ends in "…". Segments, and compact pills, take smaller sizes
  (`SEGMENT_PADDING`, `SEGMENT_INNER_GAP`, `SEGMENT_ICON`, `SEGMENT_TEXT`).
- The chosen pill is a step up from its row (`palette.accented` and an inner edge), not the
  accent, which is left to the page's main action.

## Consequences
`pill_width` must follow every change to how `pill` lays a full-size pill out (padding, gaps, icon,
badge, text size or weight), or `PillRows` puts more pills on a row than fit. A change to the
pill's height, the bar's padding or its border moves bars off the kit's 32 px. A smaller segment
size has to keep a 300 px panel's choices on one row.

## Where
- `crates/kchess-ui/src/widgets/pills.rs`: `PillRows`, `pill_width`, `pill_bar`, `header_pills`,
  `pill_row`, `PillRow`, `pill`, `pill_tabs`, `PILL_HEIGHT`, `BAR_PADDING`, `BAR_BORDER`
- `crates/kchess-ui-nav/src/play_layout.rs`: `tab_rows`
- `crates/kchess-page-history/src/list.rs`
