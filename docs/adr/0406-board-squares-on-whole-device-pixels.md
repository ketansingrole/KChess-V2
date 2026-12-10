# 0406. A board's side is rounded down so each square is a whole number of device pixels

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Layout puts the board's edges on device pixels. A board whose square is a fractional number of
device pixels puts the squares between them, and every piece is resampled; a 1x display shows
that as blur.

## Decision
Every board side the play layout returns is rounded down to eight times a whole number of device
pixels at the window's scale factor, at least one device pixel a square, after the player's chosen
size has been applied.

## Consequences
A board is up to eight device pixels smaller than the room it has. A new way of sizing a board
must pass its side through the same rounding, or its pieces blur on a 1x display.

## Where
- `crates/kchess-ui-nav/src/play_layout.rs`: `whole_squares`, `PlayLayout::board_size_around`
