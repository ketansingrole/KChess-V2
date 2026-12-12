# 0625. A game row's columns keep their text on one line, at widths that fit their longest label

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The game rows of History, Home and Practice line up in columns. The speed column once wrapped:
"Correspondence" broke in two and doubled the row's height. The result badges of a list form a
column too, and "In progress" is the longest result label.

## Decision
- In `game_row`, the speed and rated column has a fixed width and each of its lines is
  truncated, never wrapped.
- `BADGE_WIDTH` (96 px) is the width of a column of result badges, wide enough for
  "In progress"; `badge` sets it as a minimum width, so a badge is never narrower than its label.

## Consequences
A longer label (a new result, or a translation) is cut, not wrapped, and `BADGE_WIDTH` must grow
if a result label outgrows it.

## Where
- `crates/kchess-ui-board/src/game_rows.rs`: `game_row`, `BADGE_WIDTH`, `badge`
- `crates/kchess-page-history/src/list.rs`
- `crates/kchess-page-home/src/lib.rs`
