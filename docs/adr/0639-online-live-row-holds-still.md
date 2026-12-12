# 0639. Takeback and Offer draw keep their places in the live game's row

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Takeback and Offer draw cannot be asked before the second move, or while an offer waits above
the row. If they left the row then, the buttons after them would shift: offering a draw would
slide Resign under the pointer that had just pressed Offer draw.

## Decision
`live_row` always shows Takeback and Offer draw, disabled while `live_actions` does not allow
them, rather than leaving them out.

## Consequences
A new button in the row that can become unavailable mid-game stays in place, disabled, if a
button after it could otherwise slide under the pointer.

## Where
- `crates/kchess-page-online/src/game/actions.rs`: `live_row`
