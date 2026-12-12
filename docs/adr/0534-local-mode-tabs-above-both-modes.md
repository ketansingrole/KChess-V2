# 0534. The Over the board page's mode tabs sit above the page in both modes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Over the board page has two modes, a shared board and a chess clock, chosen by tabs. If the
tabs were drawn inside one mode's layout, or at a different place in each, switching modes would
move the tabs themselves and everything around them, and the pointer that just chose a mode would
no longer be over the tabs.

## Decision
- Both modes draw the same tabs ("Shared board" and "Chess clock", `mode_tabs`) in a row of fixed
  height (`MODE_BAR`) above the page, so switching changes only what is in the board's place.
- The board is sized to leave room for that row (`LocalPage::board_size` passes `MODE_BAR` to
  `PlayLayout::board_size_in`).

The chess clock takes the shared board's place, so switching modes moves nothing else: the faces
fill a square of the board's side when the page is stacked, and otherwise the board's width by its
column's height beside the panel (`LocalPage::render_clock`). The clock's settings panel takes the
shared board's panel's place and size, with its actions (Reset, Start) at the foot as there
(`LocalPage::render_clock_panel`).

## Consequences
A change to either mode must keep the tabs in the same row at the same height, and a change to the
row's height must go through `MODE_BAR` so the board still fits under it.

## Where
- `crates/kchess-page-local/src/draw.rs`: `mode_tabs`, `MODE_BAR`, `LocalPage::board_size`
- `crates/kchess-page-local/src/clock.rs`: `LocalPage::render_clock`, `LocalPage::render_clock_panel`
